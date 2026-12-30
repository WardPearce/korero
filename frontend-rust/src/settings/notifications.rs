//! The Notifications, Speech and Update pages.

use crate::i18n::{t, t_with};
use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, IntoElement, SharedString, Stateful};

use crate::app::{KoreroApp, Route, SettingsPage, SliderKind, TextField};
use crate::components::{Button, Card, CardTitle, Checkbox, Field, FormError, Heading, Hint, IconButton, Notice, Page, Progress, Select, TextInput};
use crate::state::notifications::{
    preferences::{NotificationKind, Sound, SoundSource, SoundStyle, MAX_SPOKEN_PHRASE},
    speech, SpeechState,
};
use crate::theme::*;

/// Translation keys for each group's title, with its sounds.
const GROUPS: &[(&str, &[Sound])] = &[
    ("settings.notifications.appSounds.chat", &[Sound::Message]),
    ("settings.notifications.appSounds.voice", &[Sound::Connect, Sound::Disconnect, Sound::Channel, Sound::MemberJoined, Sound::MemberLeft, Sound::TalkRequest]),
    ("settings.notifications.appSounds.status", &[Sound::Mute, Sound::Unmute, Sound::Deafen, Sound::Undeafen, Sound::Afk, Sound::Back]),
    ("settings.notifications.appSounds.video", &[Sound::ScreenShareStart, Sound::ScreenShareStop, Sound::ScreenShareViewerJoined, Sound::ScreenShareViewerLeft, Sound::CameraStart, Sound::CameraStop]),
];

/// Each alert's sound, icon and the translation keys for its title, label and hint.
const ALERTS: &[(Sound, &str, &str, &str, &str)] = &[
    (Sound::Poke, "bell-ring", "settings.notifications.pokesTitle", "settings.notifications.pokesLabel", "native.settings.notifications.pokesHint"),
    (Sound::Mention, "megaphone", "settings.notifications.mentionsTitle", "settings.notifications.mentionsLabel", "settings.notifications.mentionsHint"),
    (Sound::DirectMessage, "message-circle", "settings.notifications.directMessagesTitle", "settings.notifications.directMessagesLabel", "native.settings.notifications.directMessagesHint"),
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
            .child(Heading::new(t("settings.notifications.deviceHeading")).hint(t("settings.notifications.deviceHint")))
            .child(Checkbox::new("notify.allow", t("settings.notifications.allow"), master)
                .on_toggle(cx.listener(|this, checked: &bool, _, cx| this.update_notifications(|prefs| prefs.enabled = *checked, cx))))
            .child(Hint::new(t("settings.notifications.allowHint")))
            .child(Checkbox::new("notify.previews", t("settings.notifications.previews"), prefs.previews)
                .disabled(!master)
                .on_toggle(cx.listener(|this, checked: &bool, _, cx| this.update_notifications(|prefs| prefs.previews = *checked, cx))))
            .child(Hint::new(t("native.settings.notifications.offByDefaultPreviewsCan")))
            .when_some(self.notifications.save_error.clone(), |card, error| card.child(FormError::new(t_with("native.settings.notifications.notificationSettingsCouldNotBe", &[("error", &error)]))));

        let style_button = |id, icon, label, value, cx: &mut Context<Self>| {
            Button::new(id).icon(icon).label(label).selected(style == value)
                .on_click(cx.listener(move |this, _, _, cx| this.update_notifications(|prefs| prefs.set_style(value), cx)))
        };
        let volume = Card::new()
            .child(CardTitle::new(t("settings.notifications.volumeHeading")).icon("volume-2"))
            .child(Hint::new(t("settings.notifications.volumeHint")))
            .child(Field::new(t("settings.notifications.style.label"), div().flex().gap(space::XS)
                .child(style_button("style-spoken", "audio-lines", t("settings.notifications.style.spoken"), SoundStyle::Spoken, cx))
                .child(style_button("style-tones", "bell", t("settings.notifications.style.tones"), SoundStyle::Tones, cx))))
            .child(Hint::new(match style {
                SoundStyle::Spoken => t("settings.notifications.style.spokenHint"),
                SoundStyle::Tones => t("settings.notifications.style.tonesHint"),
                SoundStyle::Mixed => t("native.settings.notifications.eachSoundHasItsOwn"),
            }))
            .child(div().flex().flex_wrap().items_end().gap(space::LG)
                .child(div().flex_1().min_w(px(180.)).child(self.slider_control(SliderKind::NotificationVolume, t("settings.notifications.volume"), cx)))
                .child(Button::new("test-volume").icon("play").label(t("settings.notifications.testVolume")).tooltip(sample.label())
                    .on_click(cx.listener(move |this, _, _, cx| this.preview_sound(sample, cx)))))
            .when_some(self.notifications.sound_errors.get(&sample).cloned(), |card, error| card.child(FormError::new(error)));

        let kinds = ALERTS.iter().map(|&(sound, icon, title, label, hint)| {
            self.notification_kind(sound, icon, t(title), t(label), t(hint), cx)
        }).collect::<Vec<_>>();
        let app_sounds = Card::new()
            .child(Heading::new(t("settings.notifications.appSounds.title")).hint(t("native.settings.notifications.soundsForWhatHappensIn")))
            .children(GROUPS.iter().map(|(title, rows)| {
                div().flex().flex_col().gap(space::SM).pt(space::SM)
                    .child(div().text_size(text_small()).font_weight(FontWeight::SEMIBOLD).text_color(muted_foreground()).child(t(title)))
                    .children(rows.iter().map(|&sound| self.notification_sound_row(sound, sound.label(), false, cx)))
            }));

        Page::new("bell", t("settings.notifications.title")).id("notifications-content")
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
            .child(self.notification_sound_row(sound, t("settings.notifications.sound"), !active, cx))
            .child(Checkbox::new((sound.name(), 1_u32), t("settings.notifications.system"), settings.system)
                .disabled(!active)
                .on_toggle(cx.listener(move |this, checked: &bool, _, cx| this.update_notifications(|prefs| prefs.kind_mut(kind).system = *checked, cx))))
            .when(matches!(kind, NotificationKind::Pokes), |card| {
                card.child(div().flex().flex_col().gap(space::SM)
                    .child(div().text_size(text_small()).font_weight(FontWeight::SEMIBOLD).child(t("settings.notifications.mutedPeople")))
                    .when(prefs.muted_pokers.is_empty(), |list| list.child(Hint::new(t("settings.notifications.noMuted"))))
                    .children(prefs.muted_pokers.iter().enumerate().map(|(index, peer)| {
                        let server_id = peer.server_id.clone();
                        let account_id = peer.account_id.clone();
                        div().flex().items_center().gap(space::SM)
                            .child(div().flex_1().min_w_0().truncate().child(peer.display_name.clone()))
                            .child(Button::new(("unmute-poker", index)).small().label(t("settings.notifications.unmute")).on_click(cx.listener(move |this, _, _, cx| {
                                this.unmute_pokes(&server_id, &account_id, cx);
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
                    .child(IconButton::new("preview", "play").tooltip(t_with("settings.notifications.soundSource.preview", &[("sound", &sound.label())]))
                        .on_click(cx.listener(move |this, _, _, cx| this.preview_sound(sound, cx))))))
            .when(sound.is_placeholder(), |row| row.child(Hint::new(t("native.settings.notifications.availableToPreviewThisEvent"))));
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
                    .when(custom, |row| row.child(Button::new("reset-phrase").small().ghost().label(t("settings.notifications.customSounds.reset"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.update_notifications(|prefs| prefs.sounds.entry(sound).or_default().phrase.clear(), cx);
                        })))))
                    .child(Hint::new(t_with("settings.notifications.soundSource.speechTextHint", &[("max", &MAX_SPOKEN_PHRASE)])))
            })
            .when(!enabled, |detail| {
                detail.child(TextInput::new("recorded-phrase").value(sound.phrase()))
                    .child(Button::new("open-speech").link().small().label(t("native.settings.notifications.enableSpeechToChangeWhats"))
                        .on_click(cx.listener(|this, _, _, cx| this.go(Route::Settings(SettingsPage::Speech), cx))))
            })
    }

    fn custom_tone_row(&self, sound: Sound, saved: bool, cx: &mut Context<Self>) -> Div {
        let editing = self.notifications.tone_editor == Some(sound);
        div().flex().flex_col().gap(space::XS).pl(space::LG)
            .child(div().flex().items_center().gap(space::SM)
                .child(Hint::new(if saved { t("settings.notifications.soundSource.toneSaved") } else { t("settings.notifications.soundSource.toneUnsaved") }).flex_1())
                .child(Button::new("edit-cue").small().ghost().icon("pencil").label(if editing { t("settings.notifications.soundSource.closeEditor") } else { t("settings.notifications.soundSource.editCue") })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if editing {
                            this.notifications.tone_editor = None;
                            cx.notify();
                        } else {
                            this.edit_notification_tone(sound, cx);
                        }
                    }))))
            .when(editing, |detail| {
                detail.child(Field::new(t("settings.notifications.customSounds.source"), self.form_input(TextField::SoundCue(sound), "cue-json", "", cx)))
                    .child(Hint::new(t("native.settings.notifications.eachNoteIsInstrumentPitch")))
                    .child(div().flex().flex_wrap().gap(space::SM)
                        .child(Button::new("preview-cue").small().icon("play").label(t("settings.notifications.customSounds.preview"))
                            .on_click(cx.listener(move |this, _, _, cx| this.preview_notification_tone(sound, cx))))
                        .child(Button::new("save-cue").small().primary().label(t("settings.notifications.customSounds.save"))
                            .on_click(cx.listener(move |this, _, _, cx| this.save_notification_tone(sound, cx))))
                        .child(Button::new("reset-cue").small().ghost().label(t("settings.notifications.customSounds.reset"))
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
                .child(Hint::new(file.unwrap_or_else(|| t("settings.notifications.soundFile.none").into())).flex_1())
                .child(Button::new("choose-mp3").small().icon("upload").label(if saved { t("settings.notifications.soundFile.replace") } else { t("settings.notifications.soundFile.choose") }).disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_notification_file(sound, cx))))
                .when(saved, |row| row.child(Button::new("remove-mp3").small().ghost().label(t("settings.notifications.soundFile.remove")).disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| this.remove_notification_file(sound, cx))))))
            .child(Hint::new(t("native.settings.notifications.upTo2MbAnd")))
    }

    pub(super) fn speech_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let prefs = self.notifications.preferences.speech;
        let ready = prefs.enabled && matches!(self.notifications.speech, SpeechState::Ready(_));
        let speed = self.slider_control(SliderKind::SpeechSpeed, t("settings.speech.speed"), cx);
        let voice = Select::new("speech-voice", speech::voice_labels()).selected(Some(prefs.voice)).disabled(!prefs.enabled)
            .on_select(cx.listener(|this, index: &usize, _, cx| this.update_notifications(|prefs| prefs.speech.voice = *index, cx)));
        let status: Option<AnyElement> = if prefs.enabled {
            match &self.notifications.speech {
                SpeechState::Idle => None,
                SpeechState::Loading(percent) => Some(div().flex().flex_col().gap(space::SM)
                    .child(Hint::new(t_with("settings.speech.loading", &[("percent", &percent)])))
                    .child(Progress(f32::from(*percent) / 100.)).into_any_element()),
                SpeechState::Ready(_) => Some(Hint::new(t("native.settings.notifications.kokoroIsReadyUsingSherpa")).into_any_element()),
                SpeechState::Failed(error) => Some(div().flex().flex_col().items_start().gap(space::SM)
                    .child(FormError::new(error.clone()))
                    .child(Button::new("retry-speech").small().label(t("native.settings.notifications.retry")).on_click(cx.listener(|this, _, _, cx| this.load_speech(cx))))
                    .into_any_element()),
            }
        } else {
            None
        };

        Page::new("audio-lines", t("settings.speech.title")).id("speech-content")
            .child(Card::new()
                .child(Heading::new(t("settings.speech.heading")).hint(t("native.settings.notifications.sherpaOnnxRunsKokoroOn")))
                .child(Checkbox::new("speech.enable", t("settings.speech.enable"), prefs.enabled)
                    .on_toggle(cx.listener(|this, checked: &bool, _, cx| this.set_speech_enabled(*checked, cx))))
                .child(Hint::new(t("native.settings.notifications.offByDefaultTurnIt")))
                .child(Field::new(t("settings.speech.voice"), voice))
                .child(speed.when(!prefs.enabled, |speed| speed.opacity(0.5)))
                .child(div().flex().flex_wrap().gap(space::SM)
                    .child(Button::new("speech-preview").icon("play").label(t("settings.speech.preview")).disabled(!ready)
                        .on_click(cx.listener(|this, _, _, cx| this.preview_speech(cx))))
                    .child(Button::new("speech-stop").ghost().icon("square").label(t("settings.speech.stop")).disabled(!ready)
                        .on_click(cx.listener(|this, _, _, _| this.stop_speech()))))
                .children(status)
                .when_some(self.notifications.speech_preview_error.clone(), |card, error| card.child(FormError::new(error)))
                .when_some(self.notifications.save_error.clone(), |card, error| card.child(FormError::new(t_with("native.settings.notifications.speechSettingsCouldNotBe", &[("error", &error)])))))
            .child(Card::new()
                .child(CardTitle::new(t("settings.speech.pokesHeading")))
                .child(Checkbox::new("speech.pokes", t("settings.speech.readPokes"), prefs.read_pokes).disabled(!prefs.enabled)
                    .on_toggle(cx.listener(|this, checked: &bool, _, cx| this.update_notifications(|prefs| prefs.speech.read_pokes = *checked, cx))))
                .child(Hint::new(t("native.settings.notifications.offByDefaultHearWho"))))
            .child(Card::new()
                .child(Heading::new(t("settings.speech.messagesHeading")).hint(t("native.settings.notifications.readAloudFromMessageMenu"))))
    }

    pub(super) fn update_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::update::{Status, VERSION};
        let status = self.update.status.clone();
        let checking = status == Status::Checking;
        let available = matches!(status, Status::Available { .. });
        let message = match &status {
            Status::Idle => None,
            Status::Checking => Some(Hint::new(t("settings.update.checking")).into_any_element()),
            Status::Current => Some(Hint::new(t("settings.update.current")).into_any_element()),
            Status::Available { version, .. } => Some(Notice::new(t_with("settings.update.available", &[("version", &version)])).icon("circle-alert").into_any_element()),
            Status::Failed(error) => Some(FormError::new(t_with("native.settings.notifications.couldNotCheckForUpdates", &[("error", &error)])).into_any_element()),
        };
        settings_pane(
            "arrow-down-to-line",
            t("settings.update.title"),
            None,
            vec![Card::new()
                .child(Hint::new(t_with("settings.update.version", &[("version", &VERSION)])))
                .child(
                    Checkbox::new("update-auto", t("native.settings.notifications.checkForUpdatesAutomatically"), self.prefs.check_updates)
                        .on_toggle(cx.listener(|this, checked: &bool, _, cx| this.update_prefs(|prefs| prefs.check_updates = *checked, cx))),
                )
                .child(Hint::new(t("native.settings.notifications.lookForNewReleaseEach")))
                .children(message)
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(Button::new("update-check").label(t("settings.update.check")).disabled(checking).on_click(cx.listener(|this, _, _, cx| this.check_for_updates(false, cx))))
                        .when(available, |row| {
                            row.child(Button::new("update-download").primary().label(t("native.settings.notifications.downloadUpdate")).on_click(cx.listener(|this, _, _, cx| this.open_update_download(cx))))
                        }),
                )
                .into_any_element()],
        )
    }
}
