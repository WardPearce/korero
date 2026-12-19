use crate::i18n::t;
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::num::{NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{ensure, Context, Result};
use futures::channel::oneshot;
use rodio::buffer::SamplesBuffer;
use rodio::mixer::Mixer;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};

use super::preferences::{Sound, SpeechPreferences};
use super::{speech, tone};

const QUEUE_LIMIT: usize = 6;
const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
const MAX_FILE_SECONDS: usize = 10;

pub enum Cue {
    BuiltIn(Sound),
    CustomTone(String),
    Recording(Sound),
    File(PathBuf),
}

pub struct SpokenLine {
    pub model: Arc<speech::Model>,
    pub text: String,
    pub settings: SpeechPreferences,
}

#[derive(Default)]
pub struct Request {
    pub speech: Option<SpokenLine>,
    pub cue: Option<Cue>,
    pub fallback: Option<Sound>,
}

type PreviewReply = oneshot::Receiver<Result<(), String>>;

struct Job {
    request: Request,
    speech_epoch: u64,
    created: Instant,
    reply: Option<oneshot::Sender<Result<(), String>>>,
}

struct Players {
    mixer: Mixer,
    spoken: Option<Player>,
    sounds: Option<Player>,
}

#[derive(Default)]
struct Controls {
    players: Mutex<Option<Players>>,
    speech_epoch: AtomicU64,
    volume: AtomicU32,
}

#[derive(Default)]
pub struct Playback {
    controls: Arc<Controls>,
    queue: Option<mpsc::SyncSender<Job>>,
}

impl Playback {
    pub fn set_volume(&self, percent: u32) {
        let players = self.controls.players.lock().unwrap();
        self.controls.volume.store(percent, Ordering::Relaxed);
        if let Some(players) = players.as_ref() {
            let volume = percent as f32 / 100.;
            for player in [&players.spoken, &players.sounds].into_iter().flatten() {
                player.set_volume(volume);
            }
        }
    }

    pub fn stop_speech(&self) {
        let mut players = self.controls.players.lock().unwrap();
        self.controls.speech_epoch.fetch_add(1, Ordering::Relaxed);
        if let Some(players) = players.as_mut() {
            players.spoken = None;
        }
    }

    pub fn enqueue(&mut self, request: Request, preview: bool) -> Result<Option<PreviewReply>> {
        if self.queue.is_none() {
            let (queue, jobs) = mpsc::sync_channel(QUEUE_LIMIT);
            let controls = self.controls.clone();
            std::thread::Builder::new().name("korero-notification-audio".into()).spawn(move || run(controls, jobs))?;
            self.queue = Some(queue);
        }
        let (reply, receiver) = if preview {
            let (sender, receiver) = oneshot::channel();
            (Some(sender), Some(receiver))
        } else {
            (None, None)
        };
        let speech_epoch = self.controls.speech_epoch.load(Ordering::Relaxed);
        self.queue.as_ref().unwrap().try_send(Job { request, speech_epoch, created: Instant::now(), reply })
            .map_err(|_| anyhow::anyhow!(t("native.state.notifications.playback.notificationPlaybackIsBusyTry")))?;
        Ok(receiver)
    }
}

// The audio device stays on this thread. Decoding, synthesis and opening the device never block GPUI.
fn run(controls: Arc<Controls>, jobs: mpsc::Receiver<Job>) {
    let mut output = None;
    while let Ok(job) = jobs.recv() {
        let result = play(&controls, &mut output, &job);
        if let Some(reply) = job.reply {
            let _ = reply.send(result.map_err(|error| format!("{error:#}")));
        }
    }
}

fn play(controls: &Arc<Controls>, output: &mut Option<MixerDeviceSink>, job: &Job) -> Result<()> {
    let preview = job.reply.is_some();
    if !preview && (job.created.elapsed() >= Duration::from_secs(5) || controls.volume.load(Ordering::Relaxed) == 0) {
        return Ok(());
    }
    let epoch = job.speech_epoch;
    let still_speaking = || controls.speech_epoch.load(Ordering::Relaxed) == epoch;
    let request = &job.request;
    let mut speech = request.speech.is_some() || matches!(request.cue, Some(Cue::Recording(_)));
    if speech && !still_speaking() {
        return Ok(());
    }
    let mut clip = if let Some(line) = &request.speech {
        let controls = Arc::clone(controls);
        let audio = line.model.generate(&line.text, line.settings, move |_, _| controls.speech_epoch.load(Ordering::Relaxed) == epoch);
        if !still_speaking() {
            return Ok(());
        }
        audio.and_then(|audio| {
            let rate = u32::try_from(audio.sample_rate())?;
            ensure!(rate > 0, t("native.state.notifications.playback.kokoroReturnedInvalidSampleRate"));
            Ok(Clip::mono(audio.samples().to_vec(), rate))
        })
    } else if let Some(cue) = &request.cue {
        cue.render()
    } else {
        return Ok(());
    };
    if clip.is_err() && request.speech.is_some() && request.cue.is_some() {
        let cue = request.cue.as_ref().unwrap();
        speech = matches!(cue, Cue::Recording(_));
        clip = cue.render();
    }
    if clip.is_err() {
        if let Some(sound) = request.fallback {
            speech = false;
            clip = Cue::BuiltIn(sound).render();
        }
    }
    let clip = clip?;
    if std::env::var_os("KORERO_GPUI_AUDIO").is_some_and(|backend| backend == "synthetic") {
        return Ok(());
    }
    if output.is_none() {
        let sink = DeviceSinkBuilder::open_default_sink().context(t("native.state.notifications.playback.couldntOpenDefaultAudioOutput"))?;
        let players = Players { mixer: sink.mixer().clone(), spoken: None, sounds: None };
        *controls.players.lock().unwrap() = Some(players);
        *output = Some(sink);
    }

    let mut players = controls.players.lock().unwrap();
    let players = players.as_mut().unwrap();
    if !still_speaking() && (request.speech.is_some() || speech) {
        return Ok(());
    }
    let slot = if speech { &mut players.spoken } else { &mut players.sounds };
    if preview {
        *slot = None;
    }
    let player = slot.get_or_insert_with(|| Player::connect_new(&players.mixer));
    player.set_volume(controls.volume.load(Ordering::Relaxed) as f32 / 100.);
    if preview || player.len() < QUEUE_LIMIT {
        player.append(SamplesBuffer::new(clip.channels, clip.rate, clip.samples));
    }
    Ok(())
}

struct Clip {
    channels: NonZeroU16,
    rate: NonZeroU32,
    samples: Vec<f32>,
}

impl Clip {
    fn mono(samples: Vec<f32>, rate: u32) -> Self {
        Self { channels: NonZeroU16::MIN, rate: NonZeroU32::new(rate).unwrap(), samples }
    }

    fn tone(samples: Vec<f32>) -> Self {
        Self { channels: NonZeroU16::new(tone::CHANNELS).unwrap(), rate: NonZeroU32::new(tone::SAMPLE_RATE).unwrap(), samples }
    }
}

impl Cue {
    fn render(&self) -> Result<Clip> {
        match self {
            Self::BuiltIn(sound) => Ok(Clip::tone(tone::Cue::parse(tone::builtin(*sound))?.render())),
            Self::CustomTone(cue) => Ok(Clip::tone(tone::Cue::parse(cue)?.render())),
            Self::Recording(sound) => decode_mp3(sound.recording()),
            Self::File(path) => decode_mp3(read_mp3(path)?),
        }
    }
}

fn read_mp3(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take((MAX_FILE_BYTES + 1) as u64).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= MAX_FILE_BYTES, t("native.state.notifications.playback.chooseMp3FileUpTo"));
    Ok(bytes)
}

fn decode_mp3<B: AsRef<[u8]> + Send + Sync + 'static>(bytes: B) -> Result<Clip> {
    let byte_len = bytes.as_ref().len() as u64;
    let reader = Decoder::builder().with_data(Cursor::new(bytes)).with_hint("mp3").with_byte_len(byte_len).build()
        .context(t("native.state.notifications.playback.couldntReadMp3"))?;
    let channels = reader.channels();
    let rate = reader.sample_rate();
    let max_samples = MAX_FILE_SECONDS * rate.get() as usize * channels.get() as usize;
    let samples: Vec<_> = reader.take(max_samples + 1).collect();
    ensure!(!samples.is_empty(), t("native.state.notifications.playback.mp3ContainsNoAudio"));
    ensure!(samples.len() <= max_samples, t("native.state.notifications.playback.chooseMp3FileUpTo2"));
    Ok(Clip { channels, rate, samples })
}

pub fn import_mp3(source: &Path, destination: &Path) -> Result<String> {
    let bytes: Arc<[u8]> = read_mp3(source)?.into();
    decode_mp3(bytes.clone())?;
    let directory = destination.parent().context(t("native.state.notifications.playback.noNotificationSoundDirectory"))?;
    fs::create_dir_all(directory)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    temporary.write_all(&bytes)?;
    temporary.persist(destination)?;
    Ok(source.file_name().context(t("native.state.notifications.playback.noFileName"))?.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_has_a_recording_and_a_playable_synthesized_cue() {
        for &sound in Sound::ALL {
            for cue in [Cue::Recording(sound), Cue::BuiltIn(sound)] {
                let clip = cue.render().unwrap_or_else(|error| panic!("{}: {error}", sound.name()));
                assert!(clip.samples.iter().all(|sample| sample.is_finite()), "{}", sound.name());
                assert!(clip.samples.iter().any(|sample| sample.abs() > 0.01), "{}", sound.name());
            }
        }
    }
}
