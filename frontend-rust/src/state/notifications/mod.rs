pub mod events;
mod playback;
pub mod preferences;
pub mod speech;
pub mod tone;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt;
use gpui::{AnyWindowHandle, AppContext, Context, SystemNotification, Task, Window};

use crate::app::{KoreroApp, TextField};
use crate::appearance::Appearance;

use super::store::SavedServer;
use events::{Alert, Incoming};
use playback::{Cue, Playback, Request, SpokenLine};
use preferences::{MutedPoker, Preferences, Sound, SoundSource, MAX_SPEED, MAX_SPOKEN_PHRASE, MAX_VOLUME, MIN_SPEED};

#[derive(Default)]
pub enum SpeechState {
    #[default]
    Idle,
    Loading(u8),
    Ready(Arc<speech::Model>),
    Failed(String),
}

pub struct IncomingPoke {
    pub peer: MutedPoker,
    pub title: String,
    pub message: Option<String>,
}

pub struct Notifications {
    pub preferences: Preferences,
    pub speech: SpeechState,
    pub save_error: Option<String>,
    pub speech_preview_error: Option<String>,
    pub sound_errors: HashMap<Sound, String>,
    pub tone_editor: Option<Sound>,
    pub importing: Option<Sound>,
    pub poke: Option<IncomingPoke>,
    poke_timer: Option<Task<()>>,
    demo_files: Option<tempfile::TempDir>,
    model_cancel: Option<Arc<AtomicBool>>,
    window: AnyWindowHandle,
    playback: Playback,
    last_played: HashMap<Sound, Instant>,
}

impl Notifications {
    pub fn new(window: &Window) -> Self {
        let preferences = Preferences::default();
        let playback = Playback::default();
        playback.set_volume(preferences.volume);
        Self {
            preferences,
            playback,
            window: window.window_handle(),
            speech: SpeechState::Idle,
            save_error: None,
            speech_preview_error: None,
            sound_errors: HashMap::new(),
            tone_editor: None,
            importing: None,
            poke: None,
            poke_timer: None,
            demo_files: None,
            model_cancel: None,
            last_played: HashMap::new(),
        }
    }

    pub fn load_preferences(&mut self, mut preferences: Preferences) {
        preferences.volume = preferences.volume.min(MAX_VOLUME);
        preferences.speech.voice = speech::voice_index(preferences.speech.voice);
        preferences.speech.speed = preferences.speech.speed.clamp(MIN_SPEED, MAX_SPEED);
        self.preferences = preferences;
        self.playback.set_volume(self.preferences.volume);
    }

    fn line(&self, text: String) -> Option<SpokenLine> {
        let SpeechState::Ready(model) = &self.speech else { return None };
        self.preferences.speech.enabled.then(|| SpokenLine { model: model.clone(), text, settings: self.preferences.speech })
    }
}

impl KoreroApp {
    pub fn update_notifications(&mut self, edit: impl FnOnce(&mut Preferences), cx: &mut Context<Self>) {
        edit(&mut self.notifications.preferences);
        let preferences = &self.notifications.preferences;
        if !preferences.enabled || !preferences.pokes.enabled {
            self.dismiss_poke();
        }
        self.save_notifications();
        cx.notify();
    }

    pub fn save_notifications(&mut self) {
        if let Some(live) = &mut self.live {
            live.profile.notifications = self.notifications.preferences.clone();
            self.notifications.save_error = live.store.save_profile(&live.profile).err();
        }
    }

    pub fn set_notification_volume(&mut self, percent: u32) {
        self.notifications.preferences.volume = percent;
        self.notifications.playback.set_volume(percent);
    }

    pub fn load_speech(&mut self, cx: &mut Context<Self>) {
        if !self.notifications.preferences.speech.enabled || matches!(self.notifications.speech, SpeechState::Loading(_) | SpeechState::Ready(_)) {
            return;
        }
        let Some(cache) = Appearance::path().and_then(|path| path.parent().map(|parent| parent.join("speech-models"))) else {
            self.notifications.speech = SpeechState::Failed("No local directory for the voice model is available.".into());
            cx.notify();
            return;
        };
        self.notifications.speech = SpeechState::Loading(0);
        self.notifications.speech_preview_error = None;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.notifications.model_cancel = Some(cancelled.clone());
        let cancel_download = cancelled.clone();
        let (progress, mut updates) = futures::channel::mpsc::unbounded();
        let load = cx.background_spawn(async move {
            speech::Model::load(&cache, &cancel_download, move |percent| { let _ = progress.unbounded_send(percent); })
                .map(Arc::new).map_err(|error| format!("{error:#}"))
        });
        cx.spawn(async move |this, cx| {
            while let Some(percent) = updates.next().await {
                let _ = this.update(cx, |app, cx| {
                    app.notifications.speech = SpeechState::Loading(percent);
                    cx.notify();
                });
            }
            let result = load.await;
            let _ = this.update(cx, |app, cx| {
                app.notifications.model_cancel = None;
                if cancelled.load(Ordering::Relaxed) || !app.notifications.preferences.speech.enabled {
                    app.notifications.speech = SpeechState::Idle;
                    app.load_speech(cx);
                } else {
                    app.notifications.speech = match result { Ok(model) => SpeechState::Ready(model), Err(error) => SpeechState::Failed(error) };
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub fn set_speech_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.update_notifications(|prefs| prefs.speech.enabled = enabled, cx);
        if enabled {
            self.load_speech(cx);
        } else {
            self.stop_speech();
            self.notifications.speech_preview_error = None;
            if let Some(cancelled) = &self.notifications.model_cancel {
                cancelled.store(true, Ordering::Relaxed);
            } else {
                self.notifications.speech = SpeechState::Idle;
            }
        }
    }

    pub fn stop_speech(&self) {
        self.notifications.playback.stop_speech();
    }

    fn audio_file(&self, sound: Sound) -> Option<PathBuf> {
        let dir = if let Some(live) = &self.live {
            live.store.path("notification-sounds")?
        } else {
            self.notifications.demo_files.as_ref()?.path().to_owned()
        };
        Some(dir.join(format!("{}.mp3", sound.name())))
    }

    pub fn choose_notification_file(&mut self, sound: Sound, cx: &mut Context<Self>) {
        if self.notifications.importing.is_some() {
            return;
        }
        if self.live.is_none() && self.notifications.demo_files.is_none() {
            self.notifications.demo_files = tempfile::tempdir().ok();
        }
        let Some(destination) = self.audio_file(sound) else {
            self.notifications.sound_errors.insert(sound, "No local directory for notification sounds is available.".into());
            cx.notify();
            return;
        };
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose MP3".into()) });
        self.notifications.importing = Some(sound);
        self.notifications.sound_errors.remove(&sound);
        cx.spawn(async move |this, cx| {
            let result = match paths.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => Some(cx.background_spawn(async move { playback::import_mp3(&path, &destination) }).await),
                    None => None,
                },
                Ok(Ok(None)) => None,
                _ => Some(Err(anyhow::anyhow!("Couldn't open the file picker"))),
            };
            let _ = this.update(cx, |app, cx| {
                app.notifications.importing = None;
                match result {
                    Some(Ok(file_name)) => {
                        app.update_notifications(|prefs| prefs.sounds.entry(sound).or_default().file_name = Some(file_name), cx);
                        if app.notifications.preferences.source(sound) == SoundSource::File {
                            app.preview_sound(sound, cx);
                        }
                    }
                    Some(Err(error)) => { app.notifications.sound_errors.insert(sound, format!("{error:#}")); }
                    None => {}
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub fn remove_notification_file(&mut self, sound: Sound, cx: &mut Context<Self>) {
        if let Some(path) = self.audio_file(sound) {
            if let Err(error) = std::fs::remove_file(path) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    self.notifications.sound_errors.insert(sound, format!("Couldn't remove the MP3: {error}"));
                    cx.notify();
                    return;
                }
            }
        }
        self.notifications.sound_errors.remove(&sound);
        self.update_notifications(|prefs| prefs.sounds.entry(sound).or_default().file_name = None, cx);
    }

    pub fn edit_notification_tone(&mut self, sound: Sound, cx: &mut Context<Self>) {
        self.notifications.tone_editor = Some(sound);
        let json = self.notifications.preferences.sounds.get(&sound).and_then(|prefs| prefs.cue.clone())
            .unwrap_or_else(|| tone::builtin(sound).to_owned());
        self.set_field(TextField::SoundCue(sound), json);
        cx.notify();
    }

    pub fn save_notification_tone(&mut self, sound: Sound, cx: &mut Context<Self>) {
        let json = self.field_text(TextField::SoundCue(sound));
        match tone::Cue::parse(&json) {
            Ok(_) => {
                self.notifications.sound_errors.remove(&sound);
                self.notifications.tone_editor = None;
                self.update_notifications(|prefs| prefs.sounds.entry(sound).or_default().cue = Some(json), cx);
            }
            Err(error) => {
                self.notifications.sound_errors.insert(sound, format!("{error:#}"));
                cx.notify();
            }
        }
    }

    fn sound_request(&self, sound: Sound, allow_speech: bool) -> Request {
        let notifications = &self.notifications;
        let preferences = &notifications.preferences;
        let settings = preferences.sounds.get(&sound);
        let mut request = Request { fallback: Some(sound), ..Default::default() };
        request.cue = Some(match preferences.source(sound) {
            SoundSource::Spoken if allow_speech => {
                let phrase = settings.map(|prefs| prefs.phrase.trim()).filter(|text| !text.is_empty()).unwrap_or(sound.phrase());
                request.speech = notifications.line(phrase.chars().take(MAX_SPOKEN_PHRASE).collect());
                Cue::Recording(sound)
            }
            SoundSource::CustomTone => settings.and_then(|prefs| prefs.cue.clone()).map(Cue::CustomTone).unwrap_or(Cue::BuiltIn(sound)),
            SoundSource::File if settings.is_some_and(|prefs| prefs.file_name.is_some()) => self.audio_file(sound).map(Cue::File).unwrap_or(Cue::BuiltIn(sound)),
            _ => Cue::BuiltIn(sound),
        });
        request
    }

    pub fn preview_sound(&mut self, sound: Sound, cx: &mut Context<Self>) {
        self.preview_audio(Some(sound), self.sound_request(sound, true), cx);
    }

    pub fn preview_notification_tone(&mut self, sound: Sound, cx: &mut Context<Self>) {
        let cue = Cue::CustomTone(self.field_text(TextField::SoundCue(sound)));
        self.preview_audio(Some(sound), Request { cue: Some(cue), ..Default::default() }, cx);
    }

    pub fn preview_speech(&mut self, cx: &mut Context<Self>) {
        self.stop_speech();
        if let Some(line) = self.notifications.line("Hello from Korero. This is how spoken messages and notifications will sound.".into()) {
            self.preview_audio(None, Request { speech: Some(line), ..Default::default() }, cx);
        }
    }

    fn preview_audio(&mut self, sound: Option<Sound>, request: Request, cx: &mut Context<Self>) {
        self.set_preview_error(sound, None, cx);
        match self.notifications.playback.enqueue(request, true) {
            Ok(Some(result)) => {
                cx.spawn(async move |this, cx| {
                    let error = result.await.unwrap_or_else(|_| Err("Notification playback stopped.".into())).err();
                    let _ = this.update(cx, |app, cx| app.set_preview_error(sound, error, cx));
                }).detach();
            }
            Err(error) => self.set_preview_error(sound, Some(error.to_string()), cx),
            Ok(None) => {}
        }
    }

    fn set_preview_error(&mut self, sound: Option<Sound>, error: Option<String>, cx: &mut Context<Self>) {
        match (sound, error) {
            (Some(sound), Some(error)) => { self.notifications.sound_errors.insert(sound, error); }
            (Some(sound), None) => { self.notifications.sound_errors.remove(&sound); }
            (None, error) => self.notifications.speech_preview_error = error,
        }
        cx.notify();
    }

    pub fn announce_sound(&mut self, sound: Sound) {
        if self.notifications.preferences.sounds.get(&sound).is_some_and(|prefs| prefs.disabled) {
            return;
        }
        self.play_notification(sound, self.sound_request(sound, true));
    }

    fn play_notification(&mut self, sound: Sound, request: Request) {
        if request.speech.is_none() && request.cue.is_none() {
            return;
        }
        let now = Instant::now();
        if self.notifications.last_played.get(&sound).is_some_and(|last| now.duration_since(*last) < Duration::from_millis(90)) {
            return;
        }
        self.notifications.last_played.insert(sound, now);
        let _ = self.notifications.playback.enqueue(request, false);
    }

    pub fn receive_notification(&mut self, event: Incoming, server: &SavedServer, cx: &mut Context<Self>) {
        match event {
            Incoming::Cue(sound) => self.announce_sound(sound),
            Incoming::Alert(alert) => self.receive_alert(alert, server, cx),
        }
    }

    fn receive_alert(&mut self, alert: Alert, server: &SavedServer, cx: &mut Context<Self>) {
        let Some(kind) = alert.sound.kind() else { return };
        let prefs = &self.notifications.preferences;
        let settings = prefs.kind(kind);
        if !prefs.enabled || !settings.enabled {
            return;
        }
        let is_poke = alert.sound == Sound::Poke;
        if is_poke && prefs.muted_pokers.iter().any(|entry| entry.server_id == server.server_id && entry.account_id == alert.sender_id) {
            return;
        }

        let read_poke = is_poke && prefs.speech.enabled && prefs.speech.read_pokes;
        let mut request = if settings.sound { self.sound_request(alert.sound, !read_poke) } else { Request::default() };
        if read_poke {
            let mut phrase = format!("You've been poked by {}.", alert.sender_name);
            if let Some(message) = &alert.message {
                phrase.push_str(" They said, ");
                phrase.extend(message.chars().take(240));
            }
            request.speech = self.notifications.line(phrase);
        }
        let title = match alert.sound {
            Sound::Poke => format!("{} poked you", alert.sender_name),
            Sound::Mention => format!("{} mentioned you", alert.sender_name),
            _ => format!("New direct message from {}", alert.sender_name),
        };
        let body = alert.message.as_deref().filter(|_| prefs.previews || is_poke).map(str::to_owned).unwrap_or_else(|| {
            alert.channel_name.as_ref().map_or_else(|| server.name.clone(), |channel| format!("{channel} · {}", server.name))
        });
        self.play_notification(alert.sound, request);

        let background = self.notifications.window.update(cx, |_, window, _| {
            let background = !window.is_window_active();
            if background {
                window.request_attention();
            }
            background
        }).unwrap_or(false);
        if background && settings.system {
            let target = alert.channel_id.as_deref().unwrap_or(&alert.sender_id);
            let tag = format!("{}:{}/{target}", alert.sound.name(), server.origin);
            #[cfg(target_os = "linux")]
            let body = body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            cx.show_system_notification(SystemNotification { tag: tag.into(), title: title.clone().into(), body: body.into(), actions: Vec::new() });
        }
        if is_poke {
            let peer = MutedPoker { server_id: server.server_id.clone(), account_id: alert.sender_id, display_name: alert.sender_name };
            self.notifications.poke = Some(IncomingPoke { peer, title, message: alert.message });
            self.notifications.poke_timer = (!background).then(|| {
                let timer = cx.background_executor().timer(Duration::from_secs(10));
                cx.spawn(async move |this, cx| {
                    timer.await;
                    let _ = this.update(cx, |app, cx| { app.notifications.poke = None; cx.notify(); });
                })
            });
            cx.notify();
        }
    }

    pub fn dismiss_poke(&mut self) {
        self.notifications.poke = None;
        self.notifications.poke_timer = None;
    }

    pub fn mute_poker(&mut self, cx: &mut Context<Self>) {
        if let Some(poke) = self.notifications.poke.take() {
            self.dismiss_poke();
            self.update_notifications(|prefs| prefs.muted_pokers.push(poke.peer), cx);
        }
    }
}
