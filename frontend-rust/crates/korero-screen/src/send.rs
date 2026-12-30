use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result};
use gst::prelude::*;
use gst_webrtc::{WebRTCRTPTransceiver, WebRTCRTPTransceiverDirection, WebRTCStatsType};
use serde_json::{json, Value};
use tokio::sync::{oneshot, watch};

use crate::{
    capture::Capture,
    codec::{self, Encoder, Options, Track},
    pipeline::{element, failure, feed_video, init, share_context, source, Pipeline},
    rtc::{self, Peer},
    sdp,
    signaling::{Capabilities, Id, Room},
    surface::{self, Geometry, Memory, Path},
};

#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareStats {
    pub bitrate: u32,
    pub bytes_sent: u64,
    pub loss: Option<f64>,
    pub rtt_ms: Option<f64>,
    pub encoder: String,
    pub capture_memory: Option<Memory>,
    pub gpu_processing: bool,
}

#[derive(Clone, Debug)]
pub enum ShareStatus {
    Connecting,
    Live {
        producer_id: String,
        transport_id: String,
        codec: codec::Codec,
    },
    Ended(String),
}

pub struct Publication {
    pub status: watch::Receiver<ShareStatus>,
    pub stats: watch::Receiver<ShareStats>,
    volume: watch::Sender<u32>,
    _stop: oneshot::Sender<()>,
}

impl Publication {
    pub fn set_volume(&self, volume: u32) {
        self.volume.send_replace(volume.min(100));
    }
}

/// Publishes a capture into the current voice channel. Dropping the publication stops sending.
/// The capture can be retained by the caller for a local preview or a retry.
pub fn publish(room: Room, capture: Arc<Capture>, options: Options) -> Result<Publication> {
    options.validate()?;
    rtc::require_plugins()?;
    capture.configure_video(options.fps, options.height);
    let (updates, status) = watch::channel(ShareStatus::Connecting);
    let (stop, stopped) = oneshot::channel();
    let (volume, gain) = watch::channel(options.audio.map_or(100, |audio| audio.volume));
    let (telemetry, stats) = watch::channel(ShareStats {
        bitrate: options.bitrate,
        ..ShareStats::default()
    });
    tokio::spawn(async move {
        let mut capture_error = capture.errors();
        let error = tokio::select! {
            _ = stopped => return,
            error = capture_error.wait_for(Option::is_some) => {
                error.ok().and_then(|error| error.clone()).unwrap_or_else(|| "Screen capture stopped".into())
            }
            result = run(&room, &capture, options, &updates, gain, &telemetry) => {
                match result {
                    Ok(()) => "Screen sharing ended".into(),
                    Err(error) => format!("{error:#}"),
                }
            }
        };
        updates.send_replace(ShareStatus::Ended(error));
    });
    Ok(Publication {
        status,
        stats,
        volume,
        _stop: stop,
    })
}

async fn run(
    room: &Room,
    capture: &Capture,
    options: Options,
    status: &watch::Sender<ShareStatus>,
    gain: watch::Receiver<u32>,
    telemetry: &watch::Sender<ShareStats>,
) -> Result<()> {
    init()?;
    let caps = room.capabilities().await?;
    let encoders = codec::encoders(&caps);
    anyhow::ensure!(
        !encoders.is_empty(),
        "No installed screen-share encoder matches the server's codecs"
    );
    let mut last = None;
    loop {
        let input_caps = capture
            .frames
            .borrow()
            .as_ref()
            .context("Screen capture has no video frames")?
            .caps_owned()
            .context("Screen capture has no video format")?;
        let size = Geometry::of(&input_caps)?.fit(7680, options.height.unwrap_or(4320) as i32);
        let memory = Memory::of(&input_caps);
        let mut candidates = Vec::new();
        for encoder in &encoders {
            let Ok(factory) = element(&encoder.name) else {
                continue;
            };
            for path in surface::paths(&input_caps, &factory, size) {
                candidates.push((encoder, path));
            }
        }
        candidates.sort_by_key(|(encoder, path)| {
            (
                options.codec.is_some_and(|preferred| encoder.codec != preferred),
                !encoder.hardware,
                !path.native_output(),
                !encoder.hardware && encoder.codec != codec::Codec::Vp8,
            )
        });
        for (encoder, path) in candidates {
            status.send_replace(ShareStatus::Connecting);
            let pipeline = Pipeline::new();
            let mut bus = pipeline.errors();
            let mut active = false;
            let result = tokio::select! {
                error = failure(&mut bus) => Err(Attempt::Encoder(error)),
                result = send(room, capture, &caps, &pipeline, &input_caps, size, &path, encoder, options,
                    status, &mut active, gain.clone(), telemetry) => result,
            };
            pipeline.stop().await;
            match result {
                Err(Attempt::Encoder(error)) if !active || encoder.hardware => {
                    log::debug!(
                        "Screen encoder {} ({path:?}) could not use {memory:?}: {error:#}",
                        encoder.name
                    );
                    last = Some(error.context(format!("Encoding with {}", encoder.name)));
                }
                Err(Attempt::Encoder(error) | Attempt::Session(error)) => return Err(error),
                Ok(()) => return Ok(()),
            }
        }
        if memory == Memory::System {
            break;
        }
        // Capture can renegotiate on the original portal stream or duplication source.
        // No second prompt or new display is selected when driver interop fails.
        capture.system_frames().await?;
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("No installed screen-share encoder matches the source and server")))
}

enum Attempt {
    Encoder(anyhow::Error),
    Session(anyhow::Error),
}

#[allow(clippy::too_many_arguments)]
async fn send(
    room: &Room,
    capture: &Capture,
    caps: &Capabilities,
    pipeline: &Pipeline,
    input_caps: &gst::Caps,
    size: Geometry,
    path: &Path,
    encoder: &Encoder<'_>,
    options: Options,
    status: &watch::Sender<ShareStatus>,
    active: &mut bool,
    gain: watch::Receiver<u32>,
    telemetry: &watch::Sender<ShareStats>,
) -> Result<(), Attempt> {
    let peer = Peer::new(pipeline.gst(), &caps.ice_servers).map_err(Attempt::Session)?;
    let input = source();
    let video =
        codec::video(pipeline.gst(), &input, encoder, options, input_caps, size, path).map_err(Attempt::Encoder)?;
    let audio = match options.audio {
        Some(audio) => Some((capture.audio().await.map_err(Attempt::Session)?, audio)),
        None => None,
    };
    let mut tracks = vec![video];
    if let Some((input, audio)) = &audio {
        tracks.push(codec::audio(pipeline.gst(), &input.element, caps, *audio).map_err(Attempt::Session)?);
    }
    for track in &tracks {
        attach(&peer, track).map_err(Attempt::Encoder)?;
    }
    let ready = encoded_frame(&tracks[0].output).map_err(Attempt::Encoder)?;
    share_context(capture.device_source(), pipeline.gst());
    pipeline.play().await.map_err(Attempt::Encoder)?;

    let feed = feed_video(capture.frames.clone(), input, options.fps, true);
    tokio::pin!(feed);
    let session = async {
        tokio::time::timeout(Duration::from_secs(5), ready)
            .await
            .context("The encoder did not produce a video frame")
            .map_err(Attempt::Encoder)?
            .context("The encoder stopped")
            .map_err(Attempt::Encoder)?;
        let mut state = peer.state.clone();
        let offer = peer.offer().await.map_err(Attempt::Session)?;
        let media = sdp::send_media(&offer, &tracks).map_err(Attempt::Session)?;
        let transport = room.transport("send").await.map_err(Attempt::Session)?;
        let work = async {
            let answer = sdp::remote(&transport.options, 1, &media, false)?;
            peer.local(&offer).await?;
            let _: Value = transport
                .request(
                    "media.transport.connect",
                    json!({ "dtlsParameters": sdp::local_dtls(&offer, true)? }),
                )
                .await?;
            peer.remote(&answer).await?;
            rtc::connected(&mut state).await?;
            // Publish audio first so viewers receive both producer IDs in the initial event.
            let mut producer = None;
            for (track, media) in tracks.iter().zip(&media).rev() {
                let created: Id = transport
                    .request("media.producer.create", sdp::producer(track, media))
                    .await?;
                if track.kind == "video" {
                    producer = Some(created.id);
                }
            }
            *active = true;
            status.send_replace(ShareStatus::Live {
                producer_id: producer.context("The server did not create a video producer")?,
                transport_id: transport.options.id.clone(),
                codec: encoder.codec,
            });
            let stats = ShareStats {
                bitrate: options.bitrate,
                encoder: encoder.name.clone(),
                capture_memory: Some(Memory::of(input_caps)),
                gpu_processing: path.uses_gpu() && encoder.hardware,
                ..ShareStats::default()
            };
            let controls = adjust(&peer, &tracks, encoder.preset, stats, gain, telemetry);
            tokio::select! {
                error = rtc::disconnected(&mut state) => Err::<(), _>(error),
                _ = controls => Ok(()),
            }
        }
        .await;
        transport.close().await;
        work.map_err(Attempt::Session)
    };
    tokio::select! {
        result = session => result,
        result = &mut feed => Err(Attempt::Encoder(result.expect_err("frame feed only exits on error"))),
    }
}

async fn adjust(
    peer: &Peer,
    tracks: &[Track],
    encoder: &str,
    initial: ShareStats,
    mut gain: watch::Receiver<u32>,
    telemetry: &watch::Sender<ShareStats>,
) {
    let mut interval = tokio::time::interval(Duration::from_secs(2));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let audio = tracks.iter().find_map(|track| track.gain.as_ref());
    if let Some(audio) = audio {
        audio.set_property("volume", f64::from(*gain.borrow_and_update()) / 100.);
    }
    let video = &tracks[0];
    let target = initial.bitrate;
    let mut bitrate = target;
    let mut healthy = 0_u32;
    telemetry.send_replace(initial.clone());
    loop {
        tokio::select! {
            Ok(()) = gain.changed(), if audio.is_some() => {
                audio.unwrap().set_property("volume", f64::from(*gain.borrow_and_update()) / 100.);
            }
            _ = interval.tick() => {
                let Some(report) = peer.stats().await else { continue; };
                let mut stats = ShareStats { bitrate, ..initial.clone() };
                for (_, value) in report.iter() {
                    let Ok(entry) = value.get::<gst::Structure>() else { continue; };
                    if entry.get::<u32>("ssrc").ok() != Some(video.ssrc) { continue; }
                    match entry.get::<WebRTCStatsType>("type") {
                        Ok(WebRTCStatsType::OutboundRtp) => stats.bytes_sent = entry.get("bytes-sent").unwrap_or(0),
                        Ok(WebRTCStatsType::RemoteInboundRtp) => {
                            stats.loss = entry.get::<f64>("fraction-lost").ok().filter(|value| value.is_finite());
                            stats.rtt_ms = entry.get::<f64>("round-trip-time").ok().filter(|value| value.is_finite())
                                .map(|seconds| seconds * 1000.);
                        }
                        _ => {}
                    }
                }
                // Only adapt after an RTCP report. Treat feedback gaps as unknown network conditions.
                if let Some(loss) = stats.loss {
                    let next = if loss > 0.08 || stats.rtt_ms.is_some_and(|rtt| rtt > 500.) {
                        healthy = 0;
                        (bitrate * 3 / 4).max(500_000)
                    } else if loss < 0.02 {
                        healthy = healthy.saturating_add(1);
                        if healthy >= 3 { (bitrate + (bitrate / 10).max(100_000)).min(target) } else { bitrate }
                    } else {
                        healthy = 0;
                        bitrate
                    };
                    if next != bitrate && codec::adapt_bitrate(&video.encoder, encoder, next) {
                        bitrate = next;
                        stats.bitrate = bitrate;
                    }
                }
                telemetry.send_replace(stats);
            }
        }
    }
}

fn attach(peer: &Peer, track: &Track) -> Result<()> {
    let input = peer
        .gst
        .request_pad_simple("sink_%u")
        .context("WebRTC could not allocate an RTP input")?;
    let transceiver = input.property::<WebRTCRTPTransceiver>("transceiver");
    transceiver.set_direction(WebRTCRTPTransceiverDirection::Sendonly);

    let encoding = track
        .codec
        .codec
        .mime_type
        .split_once('/')
        .context("Invalid RTP encoding")?
        .1
        .to_ascii_uppercase();
    let mut caps = gst::Caps::builder("application/x-rtp")
        .field("media", track.kind)
        .field("encoding-name", encoding)
        .field("payload", i32::from(track.codec.preferred_payload_type))
        .field("clock-rate", track.codec.codec.clock_rate as i32)
        .field("ssrc", track.ssrc)
        .build();
    let structure = caps.get_mut().unwrap().structure_mut(0).unwrap();
    for (key, value) in &track.codec.codec.parameters {
        // The router advertises a profile and level for matching. Let the payloader report
        // the encoder's actual SPS level to webrtcbin during local negotiation.
        if key == "profile-level-id" {
            continue;
        }
        if let Some(value) = value.as_str() {
            structure.set(key, value);
        } else if value.is_number() {
            structure.set(key, value.to_string());
        }
    }
    if let Some(channels) = track.codec.codec.channels {
        structure.set("encoding-params", channels.to_string());
    }
    if track.kind == "video" {
        structure.set("rtcp-fb-nack-pli", true);
    }
    transceiver.set_codec_preferences(Some(&caps));
    track
        .output
        .static_pad("src")
        .context("The RTP payloader has no output")?
        .link(&input)?;
    Ok(())
}

fn encoded_frame(payloader: &gst::Element) -> Result<oneshot::Receiver<()>> {
    let output = payloader.static_pad("src").context("The RTP payloader has no output")?;
    let (ready, receiver) = oneshot::channel();
    let ready = std::sync::Mutex::new(Some(ready));
    output
        .add_probe(
            gst::PadProbeType::BUFFER | gst::PadProbeType::BUFFER_LIST,
            move |_, _| {
                if let Some(ready) = ready.lock().unwrap().take() {
                    let _ = ready.send(());
                }
                gst::PadProbeReturn::Remove
            },
        )
        .context("Could not monitor the video encoder")?;
    Ok(receiver)
}
