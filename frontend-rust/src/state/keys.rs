//! Shortcuts at work: recording new ones on the Shortcuts page, and turning key presses into
//! talking, muting, deafening, going AFK and leaving the voice channel.
//!
//! Keys come from two places. In the window, GPUI's key events (which can't tell left from right
//! modifiers). System-wide, [`crate::global_keys`] on X11 and Windows, which sees keys while other
//! apps are focused. While the system-wide listener runs, it alone drives the shortcuts, so a
//! press isn't counted twice.

use crate::i18n::t_with;
use std::collections::HashSet;

use futures::StreamExt;
use gpui::{Context, KeyDownEvent, KeyUpEvent, ModifiersChangedEvent, MouseButton, NavigationDirection, Task};
use korero_client::PresenceUpdate;

use super::audio_prefs::InputMode;
use super::shortcuts::{self, Action, Family, Shortcut, Shortcuts, Tracker};
use crate::app::KoreroApp;
use crate::global_keys::{self, GlobalKeys};

#[derive(Default)]
pub struct KeysUi {
    /// The Shortcuts page is waiting for a new binding for this action.
    pub capturing: Option<Action>,
    pub error: Option<String>,
    /// A lone modifier went down while capturing; it becomes the binding when released.
    capture_modifier: Option<String>,
    window: Tracker,
    window_held: HashSet<String>,
    global: Option<(GlobalKeys, Task<()>)>,
    global_tracker: Tracker,
    /// Why the system-wide listener isn't running, for the Shortcuts page.
    pub global_error: Option<String>,
}

impl KeysUi {
    pub fn global_active(&self) -> bool {
        self.global.is_some()
    }
}

fn mouse_code(button: MouseButton) -> Option<&'static str> {
    match button {
        MouseButton::Navigate(NavigationDirection::Back) => Some("Mouse4"),
        MouseButton::Navigate(NavigationDirection::Forward) => Some("Mouse5"),
        _ => None,
    }
}

impl KoreroApp {
    /// The binding for an action, if any.
    pub fn shortcut(&self, action: Action) -> Option<&Shortcut> {
        match action {
            Action::Talk => Some(&self.audio.talk_shortcut),
            Action::Whisper => self.shortcuts.whisper.as_ref(),
            action => self.shortcuts.voice.get(&action),
        }
    }

    /// Every binding that should be listened for.
    fn active_bindings(&self) -> Vec<(Action, Shortcut)> {
        let mut bindings = Vec::new();
        if self.audio.transmit_mode.uses_talk_key() {
            bindings.push((Action::Talk, self.audio.talk_shortcut.clone()));
        }
        bindings.extend(self.shortcuts.voice.iter().map(|(action, shortcut)| (*action, shortcut.clone())));
        bindings
    }

    /// Re-reads the bindings, and starts or stops the system-wide listener to match.
    pub fn refresh_shortcuts(&mut self, cx: &mut Context<Self>) {
        let bindings = self.active_bindings();
        // In the window, either side of a modifier counts: GPUI can't tell them apart.
        let window_bindings = bindings.iter().map(|(action, shortcut)| {
            let mut shortcut = shortcut.clone();
            if let Some(family) = Family::of(&shortcut.key) {
                shortcut.key = family.codes()[0].to_string();
            }
            (*action, shortcut)
        });
        let released = self.keys.window.set(window_bindings);
        self.apply_shortcuts(released, cx);
        let released = self.keys.global_tracker.set(bindings.clone());
        self.apply_shortcuts(released, cx);

        let wanted = !bindings.is_empty() && global_keys::supported() && std::env::var_os("KORERO_GPUI_NO_GLOBAL_KEYS").is_none();
        if !wanted {
            if self.keys.global.take().is_some() {
                let released = self.keys.global_tracker.release_all();
                self.apply_shortcuts(released, cx);
            }
            return;
        }
        if self.keys.global.is_some() {
            return;
        }
        let (sender, mut receiver) = futures::channel::mpsc::unbounded::<HashSet<String>>();
        match global_keys::start(sender) {
            Ok(listener) => {
                self.keys.global_error = None;
                let task = cx.spawn(async move |this, cx| {
                    while let Some(held) = receiver.next().await {
                        let alive = this.update(cx, |app, cx| app.global_keys_changed(held, cx)).is_ok();
                        if !alive {
                            return;
                        }
                    }
                });
                self.keys.global = Some((listener, task));
            }
            Err(error) => self.keys.global_error = Some(error),
        }
    }

    fn global_keys_changed(&mut self, held: HashSet<String>, cx: &mut Context<Self>) {
        if self.keys.capturing.is_some() {
            // Recording reads the window's own key events; this only tells it which side a lone
            // modifier was on.
            self.keys.global_tracker.update(held);
            return;
        }
        let changes = self.keys.global_tracker.update(held);
        self.apply_shortcuts(changes, cx);
    }

    /// Feeds the window's held keys to its tracker, unless the system-wide listener is in charge.
    fn window_keys_changed(&mut self, cx: &mut Context<Self>) {
        let changes = self.keys.window.update(self.keys.window_held.clone());
        if self.keys.global.is_none() {
            self.apply_shortcuts(changes, cx);
        }
    }

    fn apply_shortcuts(&mut self, changes: Vec<(Action, bool)>, cx: &mut Context<Self>) {
        for (action, pressed) in changes {
            self.run_shortcut(action, pressed, cx);
        }
    }

    /// What a shortcut does when pressed or released.
    fn run_shortcut(&mut self, action: Action, pressed: bool, cx: &mut Context<Self>) {
        if action == Action::Talk {
            // A plain letter talks only when it wouldn't type into a field (`isTypingTalkShortcut`).
            if pressed && self.audio.talk_shortcut.types_text() && (self.active_field.is_some() || self.composer_focused) {
                return;
            }
            match self.audio.transmit_mode {
                InputMode::PushToTalk => self.set_talking(pressed, cx),
                InputMode::ToggleToTalk if pressed => self.set_talking(!self.audio_ui.talking, cx),
                _ => {}
            }
            return;
        }
        // Voice controls work only in a voice channel; leaving works from any focused server.
        let in_voice = match &self.live {
            None => self.voice_channel.is_some(),
            Some(_) if action == Action::LeaveVoice => self.voice_server().is_some(),
            Some(_) => self.focused_snapshot().is_some_and(|snapshot| snapshot.channel_id.is_some()),
        };
        if !pressed || !in_voice {
            return;
        }
        if action == Action::LeaveVoice {
            // Leaves wherever the call is, even when another server is focused.
            match self.voice_server() {
                Some(index) if index != self.focused_server => self.leave_voice_on(index, cx),
                _ => self.leave_voice(cx),
            }
            return;
        }
        let me = self.focused_snapshot().and_then(|snapshot| snapshot.me());
        let muted = me.map_or(self.muted, |me| me.muted);
        let deafened = me.map_or(self.deafened, |me| me.deafened);
        let afk = self.afk;
        let update = match action {
            Action::Mute => PresenceUpdate { muted: Some(true), ..Default::default() },
            Action::Unmute => PresenceUpdate { muted: Some(false), ..Default::default() },
            Action::ToggleMute => PresenceUpdate { muted: Some(!muted), ..Default::default() },
            Action::Deafen => PresenceUpdate { deafened: Some(true), ..Default::default() },
            Action::Undeafen => PresenceUpdate { deafened: Some(false), ..Default::default() },
            Action::ToggleDeafen => PresenceUpdate { deafened: Some(!deafened), ..Default::default() },
            Action::GoAfk => PresenceUpdate { afk: Some(true), ..Default::default() },
            Action::ReturnFromAfk => PresenceUpdate { afk: Some(false), ..Default::default() },
            Action::ToggleAfk => PresenceUpdate { afk: Some(!afk), ..Default::default() },
            Action::Talk | Action::Whisper | Action::LeaveVoice => return,
        };
        self.send_presence(update, cx);
    }

    // ---------------------------------------------------------------------------------------
    // Window events
    // ---------------------------------------------------------------------------------------

    /// A key went down in the window. Returns whether it was used (recording a shortcut, or a
    /// shortcut that shouldn't also type).
    pub fn shortcut_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let keystroke = &event.keystroke;
        if self.keys.capturing.is_some() {
            self.keys.capture_modifier = None;
            if keystroke.key == "escape" && !keystroke.modifiers.modified() {
                self.cancel_capture(cx);
            } else if let Some(shortcut) = shortcuts::from_keystroke(keystroke) {
                self.assign_captured(shortcut, cx);
            }
            return true;
        }
        self.keys.window_held.retain(|code| Family::of(code).is_none());
        self.keys.window_held.extend(shortcuts::modifier_codes(&keystroke.modifiers));
        let Some(code) = shortcuts::code_for_gpui_key(&keystroke.key) else { return false };
        if event.is_held && self.keys.window_held.contains(&code) {
            // Key repeat: swallow it if it's a shortcut being held.
            return self.keys.global.is_none() && self.pressing_shortcut(&code);
        }
        self.keys.window_held.insert(code.clone());
        self.window_keys_changed(cx);
        self.keys.global.is_none() && self.pressing_shortcut(&code)
    }

    /// Whether a window shortcut whose key is `code` is being held, so its key press shouldn't
    /// also type into a field.
    fn pressing_shortcut(&self, code: &str) -> bool {
        self.active_bindings().iter().any(|(action, shortcut)| {
            shortcut.key == code
                && shortcut.pressed_by(&self.keys.window_held)
                && !(*action == Action::Talk && shortcut.types_text() && (self.active_field.is_some() || self.composer_focused))
        })
    }

    pub fn shortcut_key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<Self>) {
        if let Some(code) = shortcuts::code_for_gpui_key(&event.keystroke.key) {
            if self.keys.window_held.remove(&code) {
                self.window_keys_changed(cx);
            }
        }
    }

    pub fn shortcut_modifiers_changed(&mut self, event: &ModifiersChangedEvent, cx: &mut Context<Self>) {
        let modifiers: HashSet<String> = shortcuts::modifier_codes(&event.modifiers).collect();
        if self.keys.capturing.is_some() {
            if modifiers.len() == 1 && self.keys.window_held.iter().all(|code| Family::of(code).is_some()) {
                self.keys.capture_modifier = modifiers.iter().next().cloned();
            } else if modifiers.is_empty() {
                if let Some(code) = self.keys.capture_modifier.take() {
                    // A lone modifier, recorded on release. Use the side the system-wide
                    // listener saw, if it's running.
                    let family = Family::of(&code).expect("a modifier code");
                    let right = family.codes()[1];
                    let side = if self.keys.global_tracker.held().contains(right) { right } else { family.codes()[0] };
                    self.assign_captured(Shortcut { modifiers: Vec::new(), key: side.to_string() }, cx);
                }
            } else {
                self.keys.capture_modifier = None;
            }
        }
        self.keys.window_held.retain(|code| Family::of(code).is_none());
        self.keys.window_held.extend(modifiers);
        self.window_keys_changed(cx);
    }

    /// Mouse side buttons, for shortcuts bound to them.
    pub fn shortcut_mouse(&mut self, button: MouseButton, down: bool, cx: &mut Context<Self>) {
        let Some(code) = mouse_code(button) else { return };
        if down && self.keys.capturing.is_some() {
            let modifiers = self.keys.window_held.iter().filter_map(|code| Family::of(code)).collect();
            self.assign_captured(Shortcut { modifiers, key: code.to_string() }, cx);
            return;
        }
        let changed = if down { self.keys.window_held.insert(code.to_string()) } else { self.keys.window_held.remove(code) };
        if changed {
            self.window_keys_changed(cx);
        }
    }

    /// Losing focus releases what the window thought was held: the key-ups go elsewhere.
    pub fn shortcuts_window_deactivated(&mut self, cx: &mut Context<Self>) {
        self.keys.window_held.clear();
        self.keys.capture_modifier = None;
        self.window_keys_changed(cx);
    }

    // ---------------------------------------------------------------------------------------
    // Recording
    // ---------------------------------------------------------------------------------------

    /// Starts (or, pressed again, stops) recording a binding for `action`.
    pub fn capture_shortcut(&mut self, action: Action, cx: &mut Context<Self>) {
        self.keys.capturing = if self.keys.capturing == Some(action) { None } else { Some(action) };
        self.keys.capture_modifier = None;
        self.keys.error = None;
        self.active_field = None;
        cx.notify();
    }

    pub fn cancel_capture(&mut self, cx: &mut Context<Self>) {
        self.keys.capturing = None;
        self.keys.capture_modifier = None;
        cx.notify();
    }

    fn assign_captured(&mut self, shortcut: Shortcut, cx: &mut Context<Self>) {
        let Some(action) = self.keys.capturing.take() else { return };
        self.keys.capture_modifier = None;
        self.set_shortcut(action, Some(shortcut), cx);
    }

    /// Binds (or with `None`, clears) an action's shortcut. Refuses a shortcut another action
    /// already uses. Clearing the talk shortcut restores its default.
    pub fn set_shortcut(&mut self, action: Action, shortcut: Option<Shortcut>, cx: &mut Context<Self>) {
        self.keys.error = None;
        if let Some(shortcut) = &shortcut {
            let taken = [Action::Talk, Action::Whisper].into_iter().chain(Action::VOICE).find(|other| *other != action && self.shortcut(*other) == Some(shortcut));
            if let Some(other) = taken {
                self.keys.error = Some(t_with("shortcuts.conflict", &[("name", &other.label())]));
                cx.notify();
                return;
            }
        }
        match action {
            Action::Talk => {
                let shortcut = shortcut.unwrap_or_else(Shortcut::default_talk);
                self.update_audio(true, |audio| audio.talk_shortcut = shortcut, cx);
            }
            Action::Whisper => self.shortcuts.whisper = shortcut,
            action => match shortcut {
                Some(shortcut) => {
                    self.shortcuts.voice.insert(action, shortcut);
                }
                None => {
                    self.shortcuts.voice.remove(&action);
                }
            },
        }
        self.save_shortcuts();
        self.refresh_shortcuts(cx);
        cx.notify();
    }

    fn save_shortcuts(&mut self) {
        let shortcuts: Shortcuts = self.shortcuts.clone();
        if let Some(live) = self.live.as_mut() {
            live.profile.shortcuts = shortcuts;
            if let Err(error) = live.save_profile() {
                live.notice = Some(t_with("native.state.keys.couldntSaveShortcuts", &[("error", &error)]));
            }
        }
    }
}
