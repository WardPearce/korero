//! Local attachment playback with GStreamer as the audio and video clock.

use crate::i18n::{t, t_with};
use std::io::Write;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context as _, Result};
use futures::channel::mpsc as async_mpsc;
use gpui::RenderImage;
use gst::prelude::*;
use gst_app::AppSink;
use gst_video::prelude::*;
use tempfile::TempPath;

#[derive(Clone, Default)]
pub struct VideoState {
    pub frame: Option<Arc<RenderImage>>,
    pub duration: Option<Duration>,
    pub position: Duration,
    pub playing: bool,
    pub ended: bool,
    pub muted: bool,
    pub error: Option<String>,
}

pub enum Control {
    TogglePlayback,
    ToggleMute,
    Seek(f64),
}

/// Dropping the player closes its command channel and releases the file and pipeline.
pub struct Player {
    commands: mpsc::Sender<Control>,
    updates: Arc<Mutex<VideoState>>,
}

impl Player {
    pub fn open(file: TempPath) -> Result<(Self, async_mpsc::Receiver<()>)> {
        let (commands, receiver) = mpsc::channel();
        let (mut notify, notifications) = async_mpsc::channel(1);
        let updates = Arc::new(Mutex::new(VideoState { playing: true, ..VideoState::default() }));
        let state = updates.clone();
        std::thread::Builder::new().name("korero-video".into()).spawn(move || {
            if let Err(error) = play_file(&file, receiver, |update| {
                *state.lock().unwrap() = update.clone();
                let _ = notify.try_send(());
            }) {
                let mut state = state.lock().unwrap();
                state.error = Some(t_with("native.state.chat.video.cantPlayThisFile", &[("error", &error)]));
                state.playing = false;
                let _ = notify.try_send(());
            }
        })?;
        Ok((Self { commands, updates }, notifications))
    }

    pub fn state(&self) -> VideoState {
        self.updates.lock().unwrap().clone()
    }

    pub fn control(&self, control: Control) {
        let _ = self.commands.send(control);
    }
}

pub fn stage(bytes: &[u8]) -> Result<TempPath> {
    // Only local media containers enter playbin. Playlist files can reference other URLs.
    let media = matroska(bytes) || infer::get(bytes).is_some_and(|kind| matches!(kind.extension(),
        "mp4" | "m4v" | "mov" | "webm" | "mkv" | "ogg" | "opus" | "m4a" | "mp3" | "wav" | "flac"
    ));
    if !media {
        bail!(t("native.state.chat.video.thisFileIsntSupportedMedia"));
    }
    let mut file = tempfile::NamedTempFile::new().context(t("native.state.chat.video.couldntCreateTemporaryVideoFile"))?;
    file.write_all(bytes).context(t("native.state.chat.video.couldntPrepareVideoFile"))?;
    Ok(file.into_temp_path())
}

/// Whether `bytes` start with an EBML header whose DocType is WebM or Matroska. `infer` only
/// knows the DocType without padding, but muxers such as GStreamer's `webmmux` write it
/// null-terminated (`42 82 85 "webm\0"`).
fn matroska(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(64)];
    head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) && head.windows(3).enumerate().any(|(index, window)| {
        window[..2] == [0x42, 0x82] && {
            let size = usize::from(window[2] & 0x7f);
            let doctype = head.get(index + 3..index + 3 + size).unwrap_or_default();
            let doctype = doctype.strip_suffix(&[0]).unwrap_or(doctype);
            window[2] & 0x80 != 0 && (doctype == b"webm" || doctype == b"matroska")
        }
    })
}

fn play_file(file: &TempPath, commands: mpsc::Receiver<Control>, publish: impl FnMut(&VideoState)) -> Result<()> {
    gst::init().context(t("native.state.chat.video.gstreamerCouldntStart"))?;
    let uri = gst::glib::filename_to_uri(file, None)?;
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", "BGRA")
        .field("width", gst::IntRange::<i32>::new(1, 1280))
        .field("height", gst::IntRange::<i32>::new(1, 720))
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
        .build();
    let sink = AppSink::builder()
        .caps(&caps)
        .max_buffers(1)
        .drop(true)
        .wait_on_eos(false)
        .sync(true)
        .build();
    let player = gst::ElementFactory::make("playbin")
        .property("uri", uri)
        .property("video-sink", &sink)
        .build()
        .context(t("native.state.chat.video.gstreamersPlaybackPlugInsAre"))?;
    let result = play(&player, &sink, commands, publish);
    let _ = player.set_state(gst::State::Null);
    result
}

fn play(player: &gst::Element, sink: &AppSink, commands: mpsc::Receiver<Control>, mut publish: impl FnMut(&VideoState)) -> Result<()> {
    let bus = player.bus().ok_or_else(|| anyhow!(t("native.state.chat.video.playerCouldntStart")))?;
    player.set_state(gst::State::Playing)?;
    let mut state = VideoState { playing: true, ..VideoState::default() };
    publish(&state);
    let mut last_clock = Instant::now();

    loop {
        let mut changed = false;
        let interval = Duration::from_millis(if state.playing { 12 } else { 40 });
        match commands.recv_timeout(interval) {
            Ok(Control::TogglePlayback) => {
                if state.ended {
                    player.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, gst::ClockTime::ZERO)?;
                    state.ended = false;
                }
                state.playing = !state.playing;
                player.set_state(if state.playing { gst::State::Playing } else { gst::State::Paused })?;
                changed = true;
            }
            Ok(Control::ToggleMute) => {
                state.muted = !state.muted;
                player.set_property("mute", state.muted);
                changed = true;
            }
            Ok(Control::Seek(fraction)) => {
                if let Some(duration) = state.duration {
                    let target = duration.mul_f64(fraction.clamp(0., 1.));
                    if player.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
                        gst::ClockTime::from_nseconds(target.as_nanos() as u64)).is_ok()
                    {
                        if state.ended {
                            player.set_state(gst::State::Paused)?;
                            state.ended = false;
                        }
                        state.position = target;
                        changed = true;
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }

        for message in bus.iter() {
            match message.view() {
                gst::MessageView::Error(error) => bail!("{}", error.error().message()),
                gst::MessageView::Eos(_) => {
                    state.playing = false;
                    state.ended = true;
                    player.set_state(gst::State::Paused)?;
                    changed = true;
                }
                _ => {}
            }
        }
        let sample = if state.playing {
            sink.try_pull_sample(gst::ClockTime::ZERO)
        } else {
            sink.try_pull_preroll(gst::ClockTime::ZERO)
        };
        if let Some(sample) = sample {
            state.frame = Some(render_image(&sample)?);
            changed = true;
        }
        if changed || last_clock.elapsed() >= Duration::from_millis(200) {
            let duration = player.query_duration::<gst::ClockTime>().map(|time| Duration::from_nanos(time.nseconds()));
            let position = player.query_position::<gst::ClockTime>().map(|time| Duration::from_nanos(time.nseconds()));
            let position = if state.ended { duration } else { position }.unwrap_or(state.position);
            if changed || duration != state.duration || position != state.position {
                state.duration = duration;
                state.position = position;
                publish(&state);
            }
            last_clock = Instant::now();
        }
    }
}

fn render_image(sample: &gst::Sample) -> Result<Arc<RenderImage>> {
    let caps = sample.caps().ok_or_else(|| anyhow!(t("native.state.chat.video.videoFrameHasNoFormat")))?;
    let info = gst_video::VideoInfo::from_caps(caps)?;
    let buffer = sample.buffer().ok_or_else(|| anyhow!(t("native.state.chat.video.videoFrameIsEmpty")))?;
    let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info)?;
    let stride = usize::try_from(frame.plane_stride()[0])?;
    let width = info.width() as usize * 4;
    let height = info.height() as usize;
    if stride < width {
        bail!(t("native.state.chat.video.videoFrameHasInvalidRow"));
    }
    let plane = frame.plane_data(0)?;
    let mut pixels = Vec::with_capacity(width * height);
    for row in plane.chunks(stride).take(height) {
        pixels.extend_from_slice(row.get(..width).ok_or_else(|| anyhow!(t("native.state.chat.video.videoFrameIsIncomplete")))?);
    }
    let pixels = image::RgbaImage::from_raw(info.width(), info.height(), pixels)
        .ok_or_else(|| anyhow!(t("native.state.chat.video.videoFrameIsIncomplete")))?;
    Ok(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}
