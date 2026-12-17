//! The Notifications, Speech and Update pages.

use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, IntoElement, SharedString, Stateful};

use crate::app::{KoreroApp, Route, SettingsPage, SliderKind, TextField};
use crate::components::{icon, Button, Card, CardTitle, Checkbox, Field, FormError, Heading, Hint, IconButton, Notice, Page, Progress, Select, TextInput};
use crate::state::notifications::{
    preferences::{NotificationKind, Sound, SoundSource, SoundStyle, MAX_SPOKEN_PHRASE},
    speech, SpeechState,
};
use crate::theme::*;

const GROUPS: &[(&str, &[Sound])] = &[
    ("Chat", &[Sound::Message]),
    ("Voice channels", &[Sound::Connect, Sound::Disconnect, Sound::Channel, Sound::MemberJoined, Sound::MemberLeft, Sound::TalkRequest]),
    ("Your status", &[Sound::Mute, Sound::Unmute, Sound::Deafen, Sound::Undeafen, Sound::Afk, Sound::Back]),
    ("Screens and cameras", &[Sound::ScreenShareStart, Sound::ScreenShareStop, Sound::ScreenShareViewerJoined, Sound::ScreenShareViewerLeft, Sound::CameraStart, Sound::CameraStop]),
];

const ALERTS: &[(Sound, &str, &str, &str, &str)] = &[
    (Sound::Poke, "bell-ring", "Pokes", "Notify me when someone pokes me", "When turned off, incoming pokes are silent."),
    (Sound::Mention, "megaphone", "Mentions", "Notify me when someone mentions me or my role", "Covers channel messages that mention you by name or through one of your roles."),
    (Sound::DirectMessage, "message-circle", "Direct messages", "Notify me about new direct messages", "Applies to incoming direct messages on connected servers."),
];

/// `settings_pane` from before the component library: a page from a list of cards.
fn settings_pane(icon: &str, title: &str, _actions: Option<AnyElement>, cards: Vec<AnyElement>) -> Page {
    Page::new(icon.to_string(), title.to_string()).id(SharedString::from(format!("{title}-content"))).children(cards)
}

impl KoreroApp {
    pub(super) fn notifications_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let prefs = &self.notifications.preferences;
        let master = prefs.enabled;
        let style = prefs.style();
        let sample = prefs.volume_test_sound();
        let on_device = Card::new()
            .child(Heading::new("On this device").hint("Choose how Korero.chat gets your attention. These settings apply to every server on this device."))
            .child(Checkbox::new("notify.allow", "Allow notifications", master)
                .on_toggle(cx.listener(|this, checked: &bool, _, cx| this.update_notifications(|prefs| prefs.enabled = *checked, cx))))
            .child(Hint::new("Turn off to silence pokes, mentions and direct messages at once. Your choices below are kept for when you turn it back on."))
            .child(Checkbox::new("notify.previews", "Show message text in system notifications", prefs.previews)
                .disabled(!master)
                .on_toggle(cx.listener(|this, checked: &bool, _, cx| this.update_notifications(|prefs| prefs.previews = *checked, cx))))
            .child(Hint::new("Off by default. Previews can show mention text outside the app, such as on your lock screen. Direct message previews require native chat."))
            .when_some(self.notifications.save_error.clone(), |card, error| card.child(FormError::new(format!("Notification settings could not be saved ({error})."))));

        let style_button = |id, icon, label, value, cx: &mut Context<Self>| {
            Button::new(id).icon(icon).label(label).selected(style == value)
                .on_click(cx.listener(move |this, _, _, cx| this.update_notifications(|prefs| prefs.set_style(value), cx)))
        };
        let volume = Card::new()
            .child(CardTitle::new("Sounds").icon("volume-2"))
            .child(Hint::new("How app sounds play on this device. Pick a style for all of them here, or change each sound below. Volume above 100% makes every sound louder than usual."))
            .child(Field::new("Sound style", div().flex().gap(space::XS)
                .child(style_button("style-spoken", "audio-lines", "Spoken", SoundStyle::Spoken, cx))
                .child(style_button("style-tones", "bell", "Tones", SoundStyle::Tones, cx))))
            .child(Hint::new(match style {
                SoundStyle::Spoken => "A voice says what happened. Channel messages and direct messages keep a tone unless you change them below.",
                SoundStyle::Tones => "A short tone plays for each event, including any custom cues you have saved.",
                SoundStyle::Mixed => "Each sound has its own source. Pick a style to set them together.",
            }))
            .child(div().flex().flex_wrap().items_end().gap(space::LG)
                .child(div().flex_1().min_w(px(180.)).child(self.slider_control(SliderKind::NotificationVolume, "Notification volume", cx)))
                .child(Button::new("test-volume").icon("play").label("Test").tooltip(sample.label())
                    .on_click(cx.listener(move |this, _, _, cx| this.preview_sound(sample, cx)))))
            .when_some(self.notifications.sound_errors.get(&sample).cloned(), |card, error| card.child(FormError::new(error)));

        let kinds = ALERTS.iter().map(|&(sound, icon, title, label, hint)| {
            self.notification_kind(sound, icon, title, label, hint, cx)
        }).collect::<Vec<_>>();
        let app_sounds = Card::new()
            .child(Heading::new("App sounds").hint("Sounds for what happens in chat and voice. Turn any of them off, or choose a spoken phrase, a tone or an MP3 file."))
            .children(GROUPS.iter().map(|(title, rows)| {
                div().flex().flex_col().gap(space::SM).pt(space::SM)
                    .child(div().text_size(text_small()).font_weight(FontWeight::SEMIBOLD).text_color(muted_foreground()).child(*title))
                    .children(rows.iter().map(|&sound| self.notification_sound_row(sound, sound.label(), false, cx)))
            }));

        Page::new("bell", "Notifications").id("notifications-content")
            .child(on_device)
            .child(volume)
            .children(kinds)
            .child(app_sounds)
    }

    fn notification_kind(
        &self,
        sound: Sound,
        icon_name: &'static str,
        title: &'static str,
        label: &'static str,
        hint: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let kind = sound.kind().expect("notification kind");
        let prefs = &self.notifications.preferences;
        let settings = prefs.kind(kind);
        let active = prefs.enabled && settings.enabled;
        Card::new()
            .child(CardTitle::new(title).icon(icon_name))
            .child(Checkbox::new((sound.name(), 0_u32), label, settings.enabled).disabled(!prefs.enabled)
                .on_toggle(cx.listener(move |this, checked: &bool, _, cx| this.update_notifications(|prefs| prefs.kind_mut(kind).enabled = *checked, cx))))
            .child(Hint::new(hint))
            .child(self.notification_sound_row(sound, "Play a sound", !active, cx))
            .child(Checkbox::new((sound.name(), 1_u32), "Show a system notification when Korero.chat is in the background", settings.system)
                .disabled(!active)
                .on_toggle(cx.listener(move |this, checked: &bool, _, cx| this.update_notifications(|prefs| prefs.kind_mut(kind).system = *checked, cx))))
            .when(matches!(kind, NotificationKind::Pokes), |card| {
                card.child(div().flex().flex_col().gap(space::SM)
                    .child(div().text_size(text_small()).font_weight(FontWeight::SEMIBOLD).child("Muted people"))
                    .when(prefs.muted_pokers.is_empty(), |list| list.child(Hint::new("Nobody. Mute someone from an incoming poke.")))
                    .children(prefs.muted_pokers.iter().enumerate().map(|(index, peer)| {
                        let server_id = peer.server_id.clone();
                        let account_id = peer.account_id.clone();
                        div().flex().items_center().gap(space::SM)
                            .child(div().flex_1().min_w_0().truncate().child(peer.display_name.clone()))
                            .child(Button::new(("unmute-poker", index)).small().label("Unmute").on_click(cx.listener(move |this, _, _, cx| {
                                this.update_notifications(|prefs| prefs.muted_pokers.retain(|entry| entry.server_id != server_id || entry.account_id != account_id), cx);
                            })))
                    })))
            })
    }

    fn notification_sound_row(&self, sound: Sound, label: &'static str, disabled: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let prefs = &self.notifications.preferences;
        let configured = prefs.sounds.get(&sound);
        let kind = sound.kind();
        let checked = kind.map_or_else(|| !configured.is_some_and(|settings| settings.disabled), |kind| prefs.kind(kind).sound);
        let source = prefs.source(sound);
        let dropdown = Select::new("source", SoundSource::ALL.into_iter().map(SoundSource::label))
            .selected(SoundSource::ALL.iter().position(|&value| value == source))
            .on_select(cx.listener(move |this, index: &usize, _, cx| {
                let source = SoundSource::ALL[*index];
                let existing = this.notifications.preferences.sounds.get(&sound);
                let new_tone = source == SoundSource::CustomTone && !existing.is_some_and(|prefs| prefs.cue.is_some());
                let new_file = source == SoundSource::File && !existing.is_some_and(|prefs| prefs.file_name.is_some());
                this.notifications.sound_errors.remove(&sound);
                if this.notifications.tone_editor == Some(sound) {
                    this.notifications.tone_editor = None;
                }
                this.update_notifications(|prefs| prefs.sounds.entry(sound).or_default().source = Some(source), cx);
                if new_tone {
                    this.edit_notification_tone(sound, cx);
                }
                if new_file {
                    this.choose_notification_file(sound, cx);
                }
            }));

        let row = div().id(SharedString::from(format!("sound-{}", sound.name()))).flex().flex_col().gap(space::XS)
            .child(div().flex().flex_wrap().items_center().justify_between().gap(space::SM)
                .child(div().flex_1().min_w(px(190.)).child(Checkbox::new("enabled", label, checked).disabled(disabled)
                    .on_toggle(cx.listener(move |this, checked: &bool, _, cx| this.update_notifications(|prefs| {
                        if let Some(kind) = kind {
                            prefs.kind_mut(kind).sound = *checked;
                        } else {
                            prefs.sounds.entry(sound).or_default().disabled = !*checked;
                        }
                    }, cx)))))
                .child(div().flex().items_center().gap(space::SM)
                    .child(div().w(px(155.)).child(dropdown))
                    .child(IconButton::new("preview", "play").tooltip(format!("Play the sound for {}", sound.label()))
                        .on_click(cx.listener(move |this, _, _, cx| this.preview_sound(sound, cx))))))
            .when(sound.is_placeholder(), |row| row.child(Hint::new("Available to preview. This event comes with native screen sharing.")));
        let detail = match source {
            SoundSource::Spoken => Some(self.spoken_text_row(sound, configured.is_some_and(|prefs| !prefs.phrase.is_empty()), cx)),
            SoundSource::CustomTone => Some(self.custom_tone_row(sound, configured.is_some_and(|prefs| prefs.cue.is_some()), cx)),
            SoundSource::File => Some(self.mp3_row(sound, configured.and_then(|prefs| prefs.file_name.clone()), cx)),
            SoundSource::BuiltIn => None,
        };
        row.children(detail)
            .when_some(self.notifications.sound_errors.get(&sound).cloned(), |row, error| row.child(FormError::new(error)))
    }

    fn spoken_text_row(&self, sound: Sound, custom: bool, cx: &mut Context<Self>) -> Div {
        let enabled = self.notifications.preferences.speech.enabled;
        div().flex().flex_col().gap(space::XS).pl(space::LG)
            .when(enabled, |detail| {
                detail.child(div().flex().items_center().gap(space::SM)
                    .child(self.form_input(TextField::SoundPhrase(sound), "phrase", sound.phrase(), cx).flex_1().min_w_0())
                    .when(custom, |row| row.child(Button::new("reset-phrase").small().ghost().label("Use default")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.update_notifications(|prefs| prefs.sounds.entry(sound).or_default().phrase.clear(), cx);
                        })))))
                    .child(Hint::new(format!("Leave blank to use the default phrase. Up to {MAX_SPOKEN_PHRASE} characters.")))
            })
            .when(!enabled, |detail| {
                detail.child(TextInput::new("recorded-phrase").value(sound.phrase()))
                    .child(Button::new("open-speech").link().small().label("Enable speech to change what’s said")
                        .on_click(cx.listener(|this, _, _, cx| this.go(Route::Settings(SettingsPage::Speech), cx))))
            })
    }

    fn custom_tone_row(&self, sound: Sound, saved: bool, cx: &mut Context<Self>) -> Div {
        let editing = self.notifications.tone_editor == Some(sound);
        div().flex().flex_col().gap(space::XS).pl(space::LG)
            .child(div().flex().items_center().gap(space::SM)
                .child(Hint::new(if saved { "Playing your custom cue." } else { "Playing the built-in cue until you save your own." }).flex_1())
                .child(Button::new("edit-cue").small().ghost().icon("pencil").label(if editing { "Close editor" } else { "Edit cue" })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if editing {
                            this.notifications.tone_editor = None;
                            cx.notify();
                        } else {
                            this.edit_notification_tone(sound, cx);
                        }
                    }))))
            .when(editing, |detail| {
                detail.child(Field::new("Cue JSON", self.form_input(TextField::SoundCue(sound), "cue-json", "", cx)))
                    .child(Hint::new("Each note is [instrument, pitch, start, length, velocity]. Use bell, pluck, pad or knock. Pitch is a note name or Hz, start and length are in seconds, and velocity is 0–1. An optional swish can sweep up or down."))
                    .child(div().flex().flex_wrap().gap(space::SM)
                        .child(Button::new("preview-cue").small().icon("play").label("Preview")
                            .on_click(cx.listener(move |this, _, _, cx| this.preview_notification_tone(sound, cx))))
                        .child(Button::new("save-cue").small().primary().label("Save sound")
                            .on_click(cx.listener(move |this, _, _, cx| this.save_notification_tone(sound, cx))))
                        .child(Button::new("reset-cue").small().ghost().label("Use default")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.notifications.sound_errors.remove(&sound);
                                this.update_notifications(|prefs| prefs.sounds.entry(sound).or_default().cue = None, cx);
                                this.edit_notification_tone(sound, cx);
                            }))))
            })
    }

    fn mp3_row(&self, sound: Sound, file: Option<String>, cx: &mut Context<Self>) -> Div {
        let saved = file.is_some();
        let busy = self.notifications.importing.is_some();
        div().flex().flex_col().gap(space::XS).pl(space::LG)
            .child(div().flex().flex_wrap().items_center().gap(space::SM)
                .child(Hint::new(file.unwrap_or_else(|| "No file chosen yet. The built-in sound plays until you choose one.".into())).flex_1())
                .child(Button::new("choose-mp3").small().icon("upload").label(if saved { "Replace" } else { "Choose MP3" }).disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_notification_file(sound, cx))))
                .when(saved, |row| row.child(Button::new("remove-mp3").small().ghost().label("Remove").disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| this.remove_notification_file(sound, cx))))))
            .child(Hint::new("Up to 2 MB and 10 seconds. The file is kept on this device."))
    }

    pub(super) fn speech_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let prefs = self.notifications.preferences.speech;
        let ready = prefs.enabled && matches!(self.notifications.speech, SpeechState::Ready(_));
        let speed = self.slider_control(SliderKind::SpeechSpeed, "Speaking speed", cx);
        let voice = Select::new("speech-voice", speech::voice_labels()).selected(Some(prefs.voice)).disabled(!prefs.enabled)
            .on_select(cx.listener(|this, index: &usize, _, cx| this.update_notifications(|prefs| prefs.speech.voice = *index, cx)));
        let status: Option<AnyElement> = if prefs.enabled {
            match &self.notifications.speech {
                SpeechState::Idle => None,
                SpeechState::Loading(percent) => Some(div().flex().flex_col().gap(space::SM)
                    .child(Hint::new(format!("Loading the Kokoro speech model… {percent}%")))
                    .child(Progress(f32::from(*percent) / 100.)).into_any_element()),
                SpeechState::Ready(_) => Some(Hint::new("Kokoro is ready using Sherpa-ONNX.").into_any_element()),
                SpeechState::Failed(error) => Some(div().flex().flex_col().items_start().gap(space::SM)
                    .child(FormError::new(error.clone()))
                    .child(Button::new("retry-speech").small().label("Retry").on_click(cx.listener(|this, _, _, cx| this.load_speech(cx))))
                    .into_any_element()),
            }
        } else {
            None
        };

        Page::new("audio-lines", "Speech").id("speech-content")
            .child(Card::new()
                .child(Heading::new("Kokoro text-to-speech").hint("Sherpa-ONNX runs Kokoro on this device. It downloads the model once and keeps it for future launches. Text stays on this device."))
                .child(Checkbox::new("speech.enable", "Enable text-to-speech", prefs.enabled)
                    .on_toggle(cx.listener(|this, checked: &bool, _, cx| this.set_speech_enabled(*checked, cx))))
                .child(Hint::new("Off by default. Turn it on to choose a voice, customise spoken notifications and hear pokes read aloud."))
                .child(Field::new("Voice", voice))
                .child(speed.when(!prefs.enabled, |speed| speed.opacity(0.5)))
                .child(div().flex().flex_wrap().gap(space::SM)
                    .child(Button::new("speech-preview").icon("play").label("Preview voice").disabled(!ready)
                        .on_click(cx.listener(|this, _, _, cx| this.preview_speech(cx))))
                    .child(Button::new("speech-stop").ghost().icon("square").label("Stop reading").disabled(!ready)
                        .on_click(cx.listener(|this, _, _, _| this.stop_speech()))))
                .children(status)
                .when_some(self.notifications.speech_preview_error.clone(), |card, error| card.child(FormError::new(error)))
                .when_some(self.notifications.save_error.clone(), |card, error| card.child(FormError::new(format!("Speech settings could not be saved ({error}).")))))
            .child(Card::new()
                .child(CardTitle::new("Automatic poke reading"))
                .child(Checkbox::new("speech.pokes", "Read pokes aloud automatically", prefs.read_pokes).disabled(!prefs.enabled)
                    .on_toggle(cx.listener(|this, checked: &bool, _, cx| this.update_notifications(|prefs| prefs.speech.read_pokes = *checked, cx))))
                .child(Hint::new("Off by default. Hear who poked you and their message. Automatic reading requires poke notifications and has its own sound control.")))
            .child(Card::new()
                .child(Heading::new("Read chat messages").hint("Read aloud from a message menu is still pending in the native client.")))
    }

    pub(crate) fn poke_banner(&self, cx: &mut Context<Self>) -> Option<Div> {
        let poke = self.notifications.poke.as_ref()?;
        Some(div().flex().items_center().gap(space::LG).border_b_1().border_color(border()).bg(muted()).p(ui_gap())
            .child(icon("bell-ring", 18., primary()))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(space::XS)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(poke.title.clone()))
                .when_some(poke.message.clone(), |this, message| this.child(div().truncate().child(message))))
            .child(Button::new("mute-poker").small().label("Mute sender").on_click(cx.listener(|this, _, _, cx| this.mute_poker(cx))))
            .child(IconButton::new("dismiss-poke", "x").tooltip("Dismiss poke").on_click(cx.listener(|this, _, _, cx| {
                this.dismiss_poke();
                cx.notify();
            }))))
    }

    pub(super) fn update_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        settings_pane(
            "arrow-down-to-line",
            "Update",
            None,
            vec![Card::new()
                .child(Hint::new("Installed version 0.42.0"))
                .child(self.check("update.auto", "Automatically install updates", cx))
                .child(Hint::new("Download updates in the background and install them when you quit Korero.chat."))
                .child(Notice::new("Version 0.43.0 is ready to install.").icon("circle-alert"))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(Button::new("update-check").label("Check for updates"))
                        .child(Button::new("update-install").primary().label("Install and restart")),
                )
                .into_any_element()],
        )
    }
}
