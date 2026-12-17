use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result};
use gst::prelude::*;
use gst_webrtc::WebRTCRTPTransceiver;
use serde_json::{json, Value};
use tokio::sync::watch;

use crate::{
    codec::{av1_depayloader, can_decode, RtpCodecName},
    pipeline::{chain, element, failure, init, Pipeline},
    rtc::{self, Peer},
    sdp::{self, Media},
    signaling::{Consumer, Room, Transport},
    video::{self, FrameFormat, FrameHandler},
};

#[derive(Clone)]
pub struct WatchSource {
    pub producer_id: String,
    pub audio_producer_id: Option<String>,
    pub frames: FrameHandler,
    pub format: FrameFormat,
    pub volume: u32,
}

#[derive(Clone, Default)]
pub struct WatchStatus {
    pub transport_id: Option<String>,
    pub error: Option<String>,
    pub stream_errors: HashMap<String, String>,
}

pub struct Watch {
    desired: watch::Sender<Vec<WatchSource>>,
    pub status: watch::Receiver<WatchStatus>,
    _stop: tokio::sync::oneshot::Sender<()>,
}

impl Watch {
    pub fn set_sources(&self, sources: Vec<WatchSource>) {
        self.desired.send_if_modified(|current| {
            let unchanged = current.len() == sources.len()
                && current.iter().all(|old| {
                    sources.iter().any(|new| {
                        old.producer_id == new.producer_id
                            && old.audio_producer_id == new.audio_producer_id
                            && old.volume == new.volume
                            && old.format == new.format
                            && Arc::ptr_eq(&old.frames, &new.frames)
                    })
                });
            if !unchanged {
                *current = sources;
            }
            !unchanged
        });
    }
}

/// Watches any number of producers on one receive transport, as required by the Korero router.
/// Drop this handle to stop every subscription.
pub fn watch(room: Room, sources: Vec<WatchSource>) -> Watch {
    let (desired, mut commands) = watch::channel(sources);
    let (status, updates) = watch::channel(WatchStatus::default());
    let (stop, stopped) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let result = tokio::select! {
            _ = stopped => return,
            result = receive_when_requested(&room, &mut commands, &status) => result,
        };
        if let Err(error) = result {
            status.send_modify(|status| status.error = Some(format!("{error:#}")));
        }
    });
    Watch {
        desired,
        status: updates,
        _stop: stop,
    }
}

async fn receive_when_requested(
    room: &Room,
    commands: &mut watch::Receiver<Vec<WatchSource>>,
    status: &watch::Sender<WatchStatus>,
) -> Result<()> {
    init()?;
    loop {
        status.send_replace(WatchStatus::default());
        // Let an empty selection finish closing its transport before a later selection
        // opens another one. The server permits one screen receiver per connection.
        commands.wait_for(|sources| !sources.is_empty()).await?;
        receive(room, commands, status).await?;
    }
}

async fn receive(
    room: &Room,
    commands: &mut watch::Receiver<Vec<WatchSource>>,
    status: &watch::Sender<WatchStatus>,
) -> Result<()> {
    let caps = room.capabilities().await?;
    let mut codecs: Vec<_> = caps
        .codecs
        .into_iter()
        .filter(|entry| RtpCodecName::of(&entry.codec.mime_type).is_some_and(|codec| can_decode(&codec)))
        .collect();
    for codec in &mut codecs {
        codec
            .codec
            .rtcp_feedback
            .retain(|feedback| feedback.kind == "nack" && feedback.parameter == "pli");
    }
    anyhow::ensure!(
        codecs.iter().any(|codec| codec.kind == "video"),
        "No supported screen-share decoder is installed"
    );
    let pipeline = Pipeline::new();
    let mut bus = pipeline.errors();
    let peer = Peer::new(pipeline.gst(), &caps.ice_servers)?;
    let transport = room.transport("receive").await?;
    status.send_modify(|status| status.transport_id = Some(transport.options.id.clone()));
    let pads = PadLinks::default();
    pads.connect(&peer);
    let mut receiver = Receiver {
        pipeline: &pipeline,
        peer,
        transport: &transport,
        pads,
        capabilities: json!({ "codecs": codecs }),
        slots: Vec::new(),
        version: 0,
    };
    pipeline.play().await?;
    let result = tokio::select! {
        error = failure(&mut bus) => Err(error),
        result = receiver.run(commands, status) => result,
    };
    drop(receiver);
    pipeline.stop().await;
    transport.close().await;
    result
}

struct Receiver<'a> {
    pipeline: &'a Pipeline,
    peer: Peer,
    transport: &'a Transport,
    pads: PadLinks,
    capabilities: Value,
    slots: Vec<Slot>,
    version: u32,
}

struct Slot {
    media: Media,
    active: Option<Subscription>,
}

struct Subscription {
    producer: String,
    consumer: String,
    branch: Branch,
}

impl Receiver<'_> {
    async fn run(
        &mut self,
        commands: &mut watch::Receiver<Vec<WatchSource>>,
        status: &watch::Sender<WatchStatus>,
    ) -> Result<()> {
        let mut connection = self.peer.state.clone();
        let failed = rtc::disconnected(&mut connection);
        tokio::pin!(failed);
        loop {
            let desired = commands.borrow_and_update().clone();
            if desired.is_empty() {
                return Ok(());
            }
            let errors = self.reconcile(&desired).await?;
            status.send_modify(|status| status.stream_errors = errors);
            tokio::select! {
                result = commands.changed() => if result.is_err() { return Ok(()); },
                error = &mut failed, if self.version != 0 => return Err(error),
            }
        }
    }

    async fn reconcile(&mut self, desired: &[WatchSource]) -> Result<HashMap<String, String>> {
        let requested: Vec<_> = desired
            .iter()
            .flat_map(|source| {
                std::iter::once((&source.producer_id, source, false))
                    .chain(source.audio_producer_id.iter().map(move |id| (id, source, true)))
            })
            .collect();

        let mut removed = Vec::new();
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let Some(active) = &slot.active else { continue };
            if let Some((_, source, _)) = requested.iter().find(|(id, _, _)| *id == &active.producer) {
                active.branch.set_volume(source.volume);
            } else {
                let active = slot.active.take().unwrap();
                slot.media.ssrc = None;
                close_consumer(self.transport, &active.consumer).await;
                removed.push((index as u32, active.branch));
            }
        }

        let mut errors = HashMap::new();
        let mut added = Vec::new();
        for (id, source, audio) in requested {
            if self
                .slots
                .iter()
                .any(|slot| slot.active.as_ref().is_some_and(|track| &track.producer == id))
            {
                continue;
            }
            if audio
                && !self.slots.iter().any(|slot| {
                    slot.active
                        .as_ref()
                        .is_some_and(|track| track.producer == source.producer_id)
                })
            {
                continue;
            }
            match self.subscribe(id, source).await {
                Ok(consumer) => added.push(consumer),
                Err(error) => {
                    let kind = if audio { "Screen audio" } else { "Screen video" };
                    errors
                        .entry(source.producer_id.clone())
                        .or_insert_with(|| format!("{kind}: {error:#}"));
                }
            }
        }
        if !added.is_empty() || !removed.is_empty() {
            self.negotiate().await?;
            for consumer in &added {
                let _: Value = self
                    .transport
                    .request("media.consumer.resume", json!({ "consumerId": consumer }))
                    .await?;
            }
        }
        for (index, branch) in removed {
            self.pads.remove(index, &branch.sink);
            let bin = branch.bin;
            let pipeline = self.pipeline.gst().clone();
            tokio::task::spawn_blocking(move || -> Result<()> {
                bin.set_state(gst::State::Null)?;
                pipeline.remove(&bin)?;
                Ok(())
            })
            .await??;
        }
        Ok(errors)
    }

    async fn subscribe(&mut self, id: &str, source: &WatchSource) -> Result<String> {
        let consumer: Consumer = self
            .transport
            .request(
                "media.consumer.create",
                json!({
                    "producerId": id, "rtpCapabilities": self.capabilities,
                }),
            )
            .await?;
        let result = self.add(id, &consumer, source).await;
        if result.is_err() {
            close_consumer(self.transport, &consumer.id).await;
        }
        result.map(|()| consumer.id)
    }

    async fn add(&mut self, producer: &str, consumer: &Consumer, source: &WatchSource) -> Result<()> {
        let parameters = &consumer.rtp_parameters;
        let codec = parameters
            .codecs
            .first()
            .context("The media server supplied no RTP codec")?;
        let format = RtpCodecName::of(&codec.codec.mime_type).context("Unsupported screen-share codec")?;
        let ssrc = parameters
            .encodings
            .first()
            .context("The media server supplied no RTP encoding")?
            .ssrc;
        let branch = Branch::new(format, source.frames.clone(), source.format, source.volume)?;
        self.pipeline.gst().add(&branch.bin)?;
        if let Err(error) = branch.bin.sync_state_with_parent() {
            let _ = branch.bin.set_state(gst::State::Null);
            let _ = self.pipeline.gst().remove(&branch.bin);
            return Err(error.into());
        }
        // Preserve the negotiated BUNDLE tag and reuse idle m-lines of the same format.
        // Slots being removed in this update stay linked until the offer is answered.
        let index = self
            .slots
            .iter()
            .enumerate()
            .find_map(|(index, slot)| {
                (slot.active.is_none()
                    && slot.media.kind == consumer.kind
                    && slot.media.codecs == parameters.codecs
                    && !self.pads.contains(index as u32))
                .then_some(index)
            })
            .unwrap_or(self.slots.len());
        self.pads.insert(index as u32, branch.sink.clone(), &self.peer);
        let slot = Slot {
            media: Media {
                mid: format!("screen{index}"),
                kind: consumer.kind.clone(),
                codecs: parameters.codecs.clone(),
                ssrc: Some(ssrc),
            },
            active: Some(Subscription {
                producer: producer.into(),
                consumer: consumer.id.clone(),
                branch,
            }),
        };
        if index == self.slots.len() {
            self.slots.push(slot);
        } else {
            self.slots[index] = slot;
        }
        Ok(())
    }

    async fn negotiate(&mut self) -> Result<()> {
        self.version += 1;
        let media = self
            .slots
            .iter()
            .map(|slot| Media {
                mid: slot.media.mid.clone(),
                kind: slot.media.kind.clone(),
                codecs: slot.media.codecs.clone(),
                ssrc: slot.media.ssrc,
            })
            .collect::<Vec<_>>();
        let offer = sdp::remote(&self.transport.options, self.version, &media, true)?;
        self.peer.remote(&offer).await?;
        let answer = self.peer.answer().await?;
        if self.version == 1 {
            let _: Value = self
                .transport
                .request(
                    "media.transport.connect",
                    json!({ "dtlsParameters": sdp::local_dtls(&answer, false)? }),
                )
                .await?;
        }
        self.peer.local(&answer).await?;
        if self.version == 1 {
            rtc::connected(&mut self.peer.state.clone()).await?;
        }
        Ok(())
    }
}

async fn close_consumer(transport: &Transport, id: &str) {
    let _ = transport
        .request::<Value>("media.consumer.close", json!({ "consumerId": id }))
        .await;
}

/// Routes webrtcbin's receive pads to the branch watching each m-line.
#[derive(Clone, Default)]
struct PadLinks(Arc<Mutex<Links>>);

#[derive(Default)]
struct Links {
    sinks: HashMap<u32, gst::Pad>,
    /// Pads that drop their buffers. Branches are registered before each renegotiation,
    /// so a pad without one belongs to a stale stream.
    idle: Vec<gst::Pad>,
}

impl PadLinks {
    fn connect(&self, peer: &Peer) {
        let links = self.clone();
        peer.gst.connect_pad_added(move |_, pad| links.link(pad));
    }

    fn link(&self, pad: &gst::Pad) {
        if pad.direction() != gst::PadDirection::Src || pad.is_linked() {
            return;
        }
        let transceiver = pad.property::<WebRTCRTPTransceiver>("transceiver");
        let mut links = self.0.lock().unwrap();
        // A drained pad carries an SSRC from an ended subscription. Its m-line may now
        // belong to a new consumer, which arrives on a pad of its own.
        if links.idle.contains(pad) {
            return;
        }
        let sink = links.sinks.get(&transceiver.mlineindex()).cloned();
        if !sink.is_some_and(|sink| pad.link(&sink).is_ok()) {
            links.drain(pad);
        }
    }

    fn insert(&self, index: u32, sink: gst::Pad, peer: &Peer) {
        self.0.lock().unwrap().sinks.insert(index, sink);
        for pad in peer.gst.src_pads() {
            self.link(&pad);
        }
    }

    fn contains(&self, index: u32) -> bool {
        self.0.lock().unwrap().sinks.contains_key(&index)
    }

    fn remove(&self, index: u32, sink: &gst::Pad) {
        let mut links = self.0.lock().unwrap();
        links.sinks.remove(&index);
        let Some(peer) = sink.peer() else { return };
        links.drain(&peer);
        let _ = peer.unlink(sink);
    }
}

impl Links {
    /// Unlinked pads return NOT_LINKED, which stops the shared ICE source for every stream.
    fn drain(&mut self, pad: &gst::Pad) {
        if self.idle.contains(pad) {
            return;
        }
        pad.add_probe(
            gst::PadProbeType::BUFFER | gst::PadProbeType::BUFFER_LIST,
            |_, _| gst::PadProbeReturn::Drop,
        );
        self.idle.push(pad.clone());
    }
}

struct Branch {
    bin: gst::Bin,
    sink: gst::Pad,
    volume: Option<gst::Element>,
}

impl Branch {
    fn new(codec: RtpCodecName, frames: FrameHandler, format: FrameFormat, gain: u32) -> Result<Self> {
        let bin = gst::Bin::new();
        let queue = gst::ElementFactory::make("queue")
            .property("max-size-time", 200_000_000_u64)
            .property("max-size-bytes", 0_u32)
            .property("max-size-buffers", 0_u32)
            .build()?;
        let mut volume = None;
        match codec {
            RtpCodecName::Opus => {
                let gain_element = element("volume")?;
                gain_element.set_property("volume", f64::from(gain.min(100)) / 100.);
                chain(
                    &bin,
                    &[
                        &queue,
                        &element("rtpopusdepay")?,
                        &element("opusdec")?,
                        &element("audioconvert")?,
                        &element("audioresample")?,
                        &gain_element,
                        &element("autoaudiosink")?,
                    ],
                )?;
                volume = Some(gain_element);
            }
            RtpCodecName::Vp8 | RtpCodecName::Vp9 => {
                let (depay, decoder) = if matches!(codec, RtpCodecName::Vp8) {
                    ("rtpvp8depay", "vp8dec")
                } else {
                    ("rtpvp9depay", "vp9dec")
                };
                let decoder = element(decoder)?;
                chain(&bin, &[&queue, &element(depay)?, &decoder])?;
                video::branch(&bin, &decoder, false, format, frames)?;
            }
            RtpCodecName::H264 | RtpCodecName::Av1 => {
                let (depay, parser) = if matches!(codec, RtpCodecName::H264) {
                    let depay = gst::ElementFactory::make("rtph264depay")
                        .property("wait-for-keyframe", true)
                        .property("request-keyframe", true).build()?;
                    (depay, "h264parse")
                } else {
                    (element(av1_depayloader().context("Missing AV1 depayloader")?)?, "av1parse")
                };
                let decode = element("decodebin")?;
                let raw = element("identity")?;
                chain(&bin, &[&queue, &depay, &element(parser)?, &decode])?;
                bin.add(&raw)?;
                let sink = raw.static_pad("sink").context("Missing video decoder output")?;
                decode.connect_pad_added(move |decoder, pad| {
                    if let Err(error) = pad.link(&sink) {
                        gst::element_error!(decoder, gst::StreamError::Decode, ("Linking screen decoder: {error}"));
                    }
                });
                video::branch(&bin, &raw, false, format, frames)?;
            }
        }
        let sink = gst::GhostPad::with_target(&queue.static_pad("sink").context("Missing RTP input")?)?;
        bin.add_pad(&sink)?;
        Ok(Self {
            bin,
            sink: sink.upcast(),
            volume,
        })
    }

    fn set_volume(&self, gain: u32) {
        if let Some(volume) = &self.volume {
            volume.set_property("volume", f64::from(gain.min(100)) / 100.);
        }
    }
}
