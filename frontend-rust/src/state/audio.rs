//! The Audio settings page and the talk key (`routes/settings/audio/+page.svelte`,
//! `audio.svelte.ts`): saved preferences applied to every session's voice, the device lists,
//! "Listen to microphone", per-person volume, and push-to-talk or toggle-to-talk.
//!
//! The talk shortcut only works while this window is focused; GPUI has no global hotkeys.

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, KeyDownEvent, KeyUpEvent, ModifiersChangedEvent, Task};
use korero_client::PresenceUpdate;

use super::audio_prefs::{AudioPreferences, TalkShortcut};
use super::runtime::{run, runtime};
use super::voice::{self, MicrophonePreview, PreviewState};
use crate::app::{KoreroApp, Modal};

/// A running "Listen to microphone".
pub struct Preview {
    monitor: Arc<MicrophonePreview>,
    pub state: PreviewState,
    /// The voice channel microphone was muted for the preview and comes back when it stops.
    muted_for_preview: bool,
    _poll: Task<()>,
}

/// What the Audio page and the talk key need besides the saved preferences.
#[derive(Default)]
pub struct AudioUi {
    /// Microphones and playback devices, once listed.
    pub devices: Option<(Vec<String>, Vec<String>)>,
    pub loading_devices: bool,
    pub preview: Option<Preview>,
    pub preview_starting: bool,
    pub preview_error: Option<String>,
    /// The talk key is held (push-to-talk) or toggled on (toggle-to-talk).
    pub talking: bool,
    /// The Shortcuts page is waiting for a new talk shortcut.
    pub capturing_shortcut: bool,
    /// Whose volume the member volume dialog is setting: account ID and display name.
    pub member_volume: Option<(String, String)>,
}

impl KoreroApp {
    /// Changes the audio preferences and applies them to voice and the preview. `save` writes
    /// them to the profile; sliders save when released.
    pub fn update_audio(&mut self, save: bool, edit: impl FnOnce(&mut AudioPreferences), cx: &mut Context<Self>) {
        let previous = self.audio.transmit_mode;
        edit(&mut self.audio);
        if previous != self.audio.transmit_mode && self.audio_ui.talking {
            self.set_talking(false, cx);
        }
        self.apply_voice_settings();
        if let Some(preview) = &self.audio_ui.preview {
            preview.monitor.configure(&self.audio);
        }
        if save {
            self.save_audio();
        }
        cx.notify();
    }

    /// Writes the audio preferences and member volumes to the profile.
    pub fn save_audio(&mut self) {
        let audio = self.audio.clone();
        if let Some(live) = self.live.as_mut() {
            live.profile.audio = audio;
            if let Err(error) = live.save_profile() {
                live.notice = Some(format!("Couldn’t save audio settings: {error}"));
            }
        }
    }

    /// Lists the audio devices off the UI thread.
    pub fn load_devices(&mut self, cx: &mut Context<Self>) {
        if self.audio_ui.loading_devices {
            return;
        }
        self.audio_ui.loading_devices = true;
        cx.spawn(async move |this, cx| {
            let devices = run(async { tokio::task::spawn_blocking(|| (voice::list_devices(true), voice::list_devices(false))).await.unwrap_or_default() }).await;
            let _ = this.update(cx, |app, cx| {
                app.audio_ui.loading_devices = false;
                app.audio_ui.devices = Some(devices);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // ---------------------------------------------------------------------------------------
    // Listen to microphone
    // ---------------------------------------------------------------------------------------

    pub fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        if self.audio_ui.preview.is_some() {
            return self.stop_preview(cx);
        }
        if self.audio_ui.preview_starting {
            return;
        }
        self.audio_ui.preview_starting = true;
        self.audio_ui.preview_error = None;
        // The preview plays your microphone back; mute it in the call meanwhile, as the web
        // client does, so the channel doesn't hear the test.
        let me = self.focused_snapshot().filter(|s| s.channel_id.is_some()).and_then(|s| s.me());
        let muted_for_preview = me.is_some_and(|me| !me.muted && !me.admin_muted);
        if muted_for_preview {
            self.send_presence(PresenceUpdate { muted: Some(true), ..Default::default() }, cx);
        }
        let prefs = self.audio.clone();
        let talking = self.audio_ui.talking;
        cx.spawn(async move |this, cx| {
            let result = run(async move { tokio::task::spawn_blocking(move || MicrophonePreview::start(&prefs)).await.map_err(|e| e.to_string()).and_then(|r| r) }).await;
            let _ = this.update(cx, |app, cx| {
                app.audio_ui.preview_starting = false;
                match result {
                    Ok(monitor) => {
                        monitor.set_talking(talking);
                        let poll = cx.spawn(async move |this, cx| loop {
                            cx.background_executor().timer(Duration::from_millis(50)).await;
                            let alive = this.update(cx, |app, cx| {
                                if let Some(preview) = app.audio_ui.preview.as_mut() {
                                    preview.state = preview.monitor.take_state();
                                    cx.notify();
                                }
                            });
                            if alive.is_err() {
                                break;
                            }
                        });
                        let preview = Preview { monitor: Arc::new(monitor), state: PreviewState::default(), muted_for_preview, _poll: poll };
                        app.audio_ui.preview = Some(preview);
                        // The page may have closed while the device opened.
                        if app.route != crate::app::Route::Settings(crate::app::SettingsPage::Audio) {
                            app.stop_preview(cx);
                        }
                    }
                    Err(error) => {
                        app.audio_ui.preview_error = Some(error);
                        if muted_for_preview {
                            app.send_presence(PresenceUpdate { muted: Some(false), ..Default::default() }, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Stops the preview and unmutes if it muted. Leaving the Audio page calls this.
    pub fn stop_preview(&mut self, cx: &mut Context<Self>) {
        let Some(preview) = self.audio_ui.preview.take() else { return };
        if preview.muted_for_preview {
            self.send_presence(PresenceUpdate { muted: Some(false), ..Default::default() }, cx);
        }
        // Closing the audio device can take a moment; keep it off the UI thread.
        let monitor = preview.monitor;
        runtime().spawn_blocking(move || drop(monitor));
        cx.notify();
    }

    // ---------------------------------------------------------------------------------------
    // Talk key
    // ---------------------------------------------------------------------------------------

    /// Presses or releases the talk key for every session and the preview.
    pub fn set_talking(&mut self, talking: bool, cx: &mut Context<Self>) {
        if self.audio_ui.talking == talking {
            return;
        }
        self.audio_ui.talking = talking;
        if let Some(live) = self.live.as_ref() {
            for voice in live.servers.iter().filter_map(|s| s.voice.as_ref()) {
                voice.set_talking(talking);
            }
        }
        if let Some(preview) = &self.audio_ui.preview {
            preview.monitor.set_talking(talking);
        }
        cx.notify();
    }

    /// The Shortcuts page's talk shortcut button: the next supported key becomes the shortcut.
    pub fn capture_talk_shortcut(&mut self, cx: &mut Context<Self>) {
        self.audio_ui.capturing_shortcut = !self.audio_ui.capturing_shortcut;
        self.active_field = None;
        cx.notify();
    }

    /// Handles the talk shortcut, or a key for the shortcut being set. Returns whether the key
    /// was used.
    pub fn talk_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let keystroke = &event.keystroke;
        if self.audio_ui.capturing_shortcut {
            if keystroke.key == "escape" {
                self.audio_ui.capturing_shortcut = false;
            } else if let Some(shortcut) = TalkShortcut::from_keystroke(keystroke) {
                self.audio_ui.capturing_shortcut = false;
                self.update_audio(true, |audio| audio.talk_shortcut = shortcut, cx);
            } else {
                // A lone modifier or an unsupported key: keep waiting.
                return true;
            }
            cx.notify();
            return true;
        }
        let mode = self.audio.transmit_mode;
        let shortcut = &self.audio.talk_shortcut;
        if !mode.uses_talk_key() || !shortcut.matches(keystroke) {
            return false;
        }
        // A plain letter talks only when it wouldn't type into a field (`isTypingTalkShortcut`).
        if shortcut.types_text() && self.active_field.is_some() {
            return false;
        }
        match mode {
            super::audio_prefs::InputMode::PushToTalk => self.set_talking(true, cx),
            _ if !event.is_held => self.set_talking(!self.audio_ui.talking, cx),
            _ => {}
        }
        true
    }

    /// Releasing the key, or one of its modifiers, ends push-to-talk
    /// (`releasesTalkShortcut`).
    pub fn talk_key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<Self>) {
        if self.audio.transmit_mode == super::audio_prefs::InputMode::PushToTalk && self.audio_ui.talking && event.keystroke.key == self.audio.talk_shortcut.key {
            self.set_talking(false, cx);
        }
    }

    pub fn talk_modifiers_changed(&mut self, event: &ModifiersChangedEvent, cx: &mut Context<Self>) {
        if self.audio.transmit_mode != super::audio_prefs::InputMode::PushToTalk || !self.audio_ui.talking {
            return;
        }
        let shortcut = &self.audio.talk_shortcut;
        let modifiers = &event.modifiers;
        let released = (shortcut.alt && !modifiers.alt) || (shortcut.ctrl && !modifiers.control) || (shortcut.shift && !modifiers.shift) || (shortcut.platform && !modifiers.platform);
        if released {
            self.set_talking(false, cx);
        }
    }

    /// Losing focus releases push-to-talk: the key-up would go to another window.
    pub fn window_deactivated(&mut self, cx: &mut Context<Self>) {
        if self.audio.transmit_mode == super::audio_prefs::InputMode::PushToTalk {
            self.set_talking(false, cx);
        }
    }

    // ---------------------------------------------------------------------------------------
    // Per-person volume
    // ---------------------------------------------------------------------------------------

    fn focused_server_id(&self) -> Option<String> {
        self.live.as_ref()?.servers.get(self.focused_server).map(|s| s.saved.server_id.clone())
    }

    /// Someone's volume on the focused server, in percent.
    pub fn member_volume(&self, account_id: &str) -> u32 {
        let Some(server_id) = self.focused_server_id() else { return 100 };
        self.live.as_ref().and_then(|live| live.profile.member_volumes.get(&server_id)).and_then(|volumes| volumes.get(account_id)).copied().unwrap_or(100)
    }

    /// Sets someone's volume on the focused server and applies it at once.
    pub fn set_member_volume(&mut self, account_id: &str, percent: u32, save: bool, cx: &mut Context<Self>) {
        let Some(server_id) = self.focused_server_id() else { return };
        let focused = self.focused_server;
        let Some(live) = self.live.as_mut() else { return };
        let percent = percent.min(super::audio_prefs::MAX_MEMBER_VOLUME);
        let volumes = live.profile.member_volumes.entry(server_id.clone()).or_default();
        if percent == 100 {
            volumes.remove(account_id);
        } else {
            volumes.insert(account_id.to_owned(), percent);
        }
        if volumes.is_empty() {
            live.profile.member_volumes.remove(&server_id);
        }
        if let Some(voice) = live.servers.get(focused).and_then(|s| s.voice.as_ref()) {
            voice.set_volume(account_id, voice::gain(percent));
        }
        if save {
            if let Err(error) = live.save_profile() {
                live.notice = Some(format!("Couldn’t save the volume: {error}"));
            }
        }
        cx.notify();
    }

    /// Opens the volume dialog for someone in the channel list.
    pub fn open_member_volume(&mut self, account_id: String, name: String, cx: &mut Context<Self>) {
        self.audio_ui.member_volume = Some((account_id, name));
        self.open_modal(Modal::MemberVolume, cx);
    }
}
