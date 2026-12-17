use std::{sync::Arc, time::Duration};

use anyhow::{bail, Context, Result};
use gst::prelude::*;
use gst_webrtc::{WebRTCRTPTransceiver, WebRTCRTPTransceiverDirection};
use serde_json::{json, Value};
use tokio::sync::{oneshot, watch};

use crate::{
    capture::Capture,
    codec::{self, Encoder, Options, Track},
    pipeline::{failure, init, source, Pipeline},
    rtc::{self, Peer},
    sdp,
    signaling::{Capabilities, Id, Room},
};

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
    _stop: oneshot::Sender<()>,
}

/// Publishes a capture into the current voice channel. Dropping the publication stops sending.
/// The capture can be retained by the caller for a local preview or a retry.
pub fn publish(room: Room, capture: Arc<Capture>, options: Options) -> Result<Publication> {
    options.validate()?;
    capture.set_fps(options.fps);
    let (updates, status) = watch::channel(ShareStatus::Connecting);
    let (stop, stopped) = oneshot::channel();
    tokio::spawn(async move {
        let mut capture_error = capture.errors();
        let error = tokio::select! {
            _ = stopped => return,
            error = capture_error.wait_for(Option::is_some) => {
                error.ok().and_then(|error| error.clone()).unwrap_or_else(|| "Screen capture stopped".into())
            }
            result = run(&room, &capture, options, &updates) => {
                match result {
                    Ok(()) => "Screen sharing ended".into(),
                    Err(error) => format!("{error:#}"),
                }
            }
        };
        updates.send_replace(ShareStatus::Ended(error));
    });
    Ok(Publication { status, _stop: stop })
}

async fn run(room: &Room, capture: &Capture, options: Options, status: &watch::Sender<ShareStatus>) -> Result<()> {
    init()?;
    let caps = room.capabilities().await?;
    let sample = capture
        .frames
        .borrow()
        .clone()
        .context("Screen capture has no video frames")?;
    let info = gst_video::VideoInfo::from_caps(sample.caps().context("Screen capture has no video format")?)?;
    let mut last = None;
    for encoder in codec::encoders(&caps, options.codec) {
        status.send_replace(ShareStatus::Connecting);
        let pipeline = Pipeline::new();
        let mut bus = pipeline.errors();
        let mut active = false;
        let result = tokio::select! {
            error = failure(&mut bus) => Err(Attempt::Encoder(error)),
            result = send(room, capture, &caps, &pipeline, &info, &encoder, options, status, &mut active) => result,
        };
        pipeline.stop().await;
        match result {
            Err(Attempt::Encoder(error)) if !active || encoder.hardware => {
                last = Some(error.context(format!("Encoding with {}", encoder.name)));
            }
            Err(Attempt::Encoder(error) | Attempt::Session(error)) => return Err(error),
            Ok(()) => return Ok(()),
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("No installed screen-share encoder matches the server's codecs")))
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
    info: &gst_video::VideoInfo,
    encoder: &Encoder<'_>,
    options: Options,
    status: &watch::Sender<ShareStatus>,
    active: &mut bool,
) -> Result<(), Attempt> {
    let peer = Peer::new(pipeline.gst(), &caps.ice_servers).map_err(Attempt::Session)?;
    let input = source();
    let video = codec::video(pipeline.gst(), &input, encoder, options, info).map_err(Attempt::Encoder)?;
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
    pipeline.play().await.map_err(Attempt::Encoder)?;

    let feed = feed(capture.frames.clone(), input);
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
            Err::<(), _>(rtc::disconnected(&mut state).await)
        }
        .await;
        transport.close().await;
        work.map_err(Attempt::Session)
    };
    tokio::select! {
        result = session => result,
        result = &mut feed => Err(Attempt::Session(result.expect_err("frame feed only exits on error"))),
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

async fn feed(mut frames: watch::Receiver<Option<gst::Sample>>, input: gst_app::AppSrc) -> Result<()> {
    loop {
        let sample = frames.borrow_and_update().clone();
        if let Some(sample) = sample {
            let mut buffer = sample.buffer_owned().context("Missing captured video buffer")?;
            // Reset capture timestamps to the WebRTC pipeline clock. Copy the buffer header only.
            buffer.make_mut().set_pts(None);
            buffer.make_mut().set_dts(None);
            let caps = sample.caps_owned().context("Missing capture format")?;
            input.push_sample(&gst::Sample::builder().buffer(&buffer).caps(&caps).build())?;
        }
        // Damage-driven sources can go quiet on a static desktop. The last frame lets the
        // encoder answer a new viewer's keyframe request without waiting for screen activity.
        if let Ok(Err(_)) = tokio::time::timeout(Duration::from_millis(500), frames.changed()).await {
            bail!("Screen capture stopped");
        }
    }
}
