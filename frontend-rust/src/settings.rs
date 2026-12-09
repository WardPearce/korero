//! `routes/settings/*`: the settings navigation and every settings page.

use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, IntoElement, Stateful};

use gpui::SharedString;

use crate::app::{KoreroApp, Route, SettingsPage, SliderKind};
use crate::state::audio_prefs::{AudioPreferences, InputMode};
use crate::state::voice::PreviewState;
use crate::theme::*;
use crate::ui::{self, Size, Variant};

const NAV: &[(SettingsPage, &str, &str)] = &[
    (SettingsPage::General, "General", "settings"),
    (SettingsPage::Appearance, "Appearance", "palette"),
    (SettingsPage::Chat, "Chat", "message-circle"),
    (SettingsPage::Audio, "Audio", "headphones"),
    (SettingsPage::Shortcuts, "Shortcuts", "keyboard"),
    (SettingsPage::Account, "Account", "user-round"),
    (SettingsPage::Identity, "Identity", "fingerprint"),
    (SettingsPage::Notifications, "Notifications", "bell"),
    (SettingsPage::Speech, "Speech", "audio-lines"),
    (SettingsPage::Update, "Update", "arrow-down-to-line"),
];

/// `.settings-nav a`
fn nav_link(id: impl Into<gpui::ElementId>, icon: &str, label: &str, current: bool, muted_text: bool) -> Stateful<Div> {
    let color = if muted_text { muted_foreground() } else { foreground() };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.))
        .min_h(px(44.))
        .px(px(8.))
        .py(px(6.))
        .rounded(radius_md())
        .border_1()
        .border_color(if current { primary() } else { gpui::transparent_black() })
        .when(current, |this| this.bg(control_selected()).font_weight(FontWeight::BOLD))
        .text_size(text_small())
        .text_color(color)
        .cursor_pointer()
        .hover(|s| s.bg(control_hover()).border_color(border()))
        .child(ui::icon(icon, 16., color))
        .child(label.to_string())
}

/// `<main class="room-pane settings-pane">`: header plus a scrolling column of cards.
pub fn settings_pane(icon: &str, title: &str, actions: Option<AnyElement>, cards: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .h_full()
        .child(
            ui::workspace_header()
                .px(px(14.))
                .child(ui::heading_icon(icon))
                .child(div().flex_1().text_size(text_heading()).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
                .children(actions),
        )
        .child(
            div()
                .id("settings-content")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap(ui_gap())
                .p(ui_gap())
                .children(cards),
        )
}

impl KoreroApp {
    pub fn render_settings(&mut self, page: SettingsPage, cx: &mut Context<Self>) -> impl IntoElement {
        let nav = div()
            .id("settings-nav")
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(4.))
            .w(px(176.))
            .h_full()
            .overflow_y_scroll()
            .px(px(8.))
            .py(px(12.))
            .bg(muted())
            .border_r_1()
            .border_color(border())
            .child(nav_link("settings-back", "arrow-left", "Back", false, true).on_click(cx.listener(|this, _, _, cx| this.go(Route::Workspace, cx))))
            .children(NAV.iter().map(|&(target, label, icon)| {
                nav_link(gpui::SharedString::from(format!("nav-{label}")), icon, label, target == page, false)
                    .on_click(cx.listener(move |this, _, _, cx| this.go(Route::Settings(target), cx)))
            }))
            .child(nav_link("nav-github", "github", "GitHub", false, false));

        let pane: AnyElement = match page {
            SettingsPage::General => self.general_page(cx).into_any_element(),
            SettingsPage::Appearance => self.appearance_page(cx).into_any_element(),
            SettingsPage::Chat => self.chat_page(cx).into_any_element(),
            SettingsPage::Audio => self.audio_page(cx).into_any_element(),
            SettingsPage::Shortcuts => self.shortcuts_page(cx).into_any_element(),
            SettingsPage::Account => self.account_page(cx),
            SettingsPage::Identity => identity_page().into_any_element(),
            SettingsPage::Notifications => self.notifications_page(cx).into_any_element(),
            SettingsPage::Speech => self.speech_page(cx).into_any_element(),
            SettingsPage::Update => self.update_page(cx).into_any_element(),
        };

        // While connected, the voice toolbar sits across the top of the settings shell.
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .when(self.voice_channel.is_some(), |this| this.child(self.voice_toolbar(cx).bg(muted())))
            .child(div().flex().flex_1().min_h_0().child(nav).child(pane))
    }

    fn general_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        settings_pane(
            "settings",
            "General",
            None,
            vec![
                ui::card()
                    .child(ui::heading("Language", "Choose the language Korero.chat uses on this device."))
                    .child(ui::select_field("language", "Display language", "System default"))
                    .into_any_element(),
                ui::card()
                    .child(ui::heading("Time format", "Choose how times are shown on chat messages and elsewhere in Korero.chat."))
                    .child(ui::select_field("time-format", "Clock", "System default"))
                    .into_any_element(),
                ui::card()
                    .child(ui::heading("Screen share fullscreen", "Choose what fullscreen fills when you watch a screen share."))
                    .child(ui::select_field("fullscreen", "Fullscreen fills", "The whole screen"))
                    .into_any_element(),
                ui::card()
                    .child(ui::heading("Startup", "Launch Korero.chat automatically when you sign in to this computer."))
                    .child(self.check("general.boot", "Start Korero.chat on boot", cx))
                    .into_any_element(),
            ],
        )
    }

    fn chat_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let preview = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Preview"))
            .child(
                div()
                    .rounded(radius_md())
                    .border_1()
                    .border_color(border())
                    .bg(background())
                    .py(px(8.))
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .px(px(12.))
                            .py(px(6.))
                            .when(self.checks.contains("chat.avatars"), |this| this.child(ui::avatar("Aroha Ngata", 32., false, false)))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(div().font_weight(FontWeight::BOLD).child("Aroha Ngata"))
                                            .when(self.checks.contains("chat.timestamps"), |this| {
                                                this.child(div().text_size(text_caption()).text_color(muted_foreground()).child("9:41 AM"))
                                            }),
                                    )
                                    .child("See you in voice.")
                                    .child("Bringing snacks."),
                            ),
                    ),
            );

        settings_pane(
            "message-circle",
            "Chat",
            None,
            vec![
                ui::card()
                    .child(ui::settings_row(
                        ui::heading("Display", "Choose how chat messages look on this device."),
                        ui::button("chat-reset", Variant::Outline, Size::Default).opacity(0.5).child("Reset"),
                    ))
                    .child(ui::select_field("density", "Density", "Comfortable"))
                    .child(self.check("chat.avatars", "Show avatars", cx))
                    .child(self.check("chat.timestamps", "Show timestamps", cx))
                    .child(self.check("chat.group", "Group consecutive messages", cx))
                    .child(ui::hint_text("Messages from the same person within a few minutes share one header."))
                    .child(self.check("chat.preview", "Preview links and media", cx))
                    .child(ui::hint_text("Show images, videos and link cards inline. Turn off to load them only when you choose."))
                    .child(preview)
                    .into_any_element(),
                ui::card()
                    .child(ui::card_title("Privacy"))
                    .child(self.check("chat.typing", "Send typing indicators", cx))
                    .child(ui::hint_text("Let others see when you’re typing a message."))
                    .into_any_element(),
            ],
        )
    }

    /// A checkbox bound to an audio preference.
    fn audio_check(&self, id: &'static str, label: &'static str, checked: bool, set: fn(&mut AudioPreferences, bool), cx: &mut Context<Self>) -> Stateful<Div> {
        ui::checkbox(id, label, checked).on_click(cx.listener(move |this, _, _, cx| this.update_audio(true, |audio| set(audio, !checked), cx)))
    }

    /// `AudioDeviceFields`' device select: "System default", the saved device if it's gone, then
    /// every device the platform lists.
    fn device_field(&mut self, input: bool, cx: &mut Context<Self>) -> Div {
        let selected = if input { self.audio.input.clone() } else { self.audio.output.clone() };
        let listed = self.audio_ui.devices.as_ref().map(|(inputs, outputs)| if input { inputs.clone() } else { outputs.clone() });
        let unavailable = !selected.is_empty() && listed.as_ref().is_some_and(|devices| !devices.contains(&selected));
        let mut options: Vec<(SharedString, bool)> = vec![("System default".into(), false)];
        let mut values: Vec<String> = vec![String::new()];
        if unavailable {
            options.push(("Saved device unavailable".into(), true));
            values.push(selected.clone());
        }
        let mut seen: Vec<String> = Vec::new();
        for name in listed.iter().flatten() {
            // `audio.devices.duplicate`: "Name (2)".
            let count = seen.iter().filter(|n| *n == name).count();
            seen.push(name.clone());
            options.push((if count == 0 { name.clone().into() } else { format!("{name} ({})", count + 1).into() }, false));
            values.push(name.clone());
        }
        let shown: SharedString = if selected.is_empty() {
            "System default".into()
        } else if unavailable {
            "Saved device unavailable".into()
        } else {
            selected.clone().into()
        };
        let id = if input { "mic-device" } else { "out-device" };
        let select = self.dropdown(id, shown, options, move |this, index, cx| {
            let value = values[index].clone();
            this.update_audio(true, |audio| if input { audio.input = value } else { audio.output = value }, cx);
        }, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(ui::field(if input { "Microphone device" } else { "Playback device" }, select))
            .when(listed.as_ref().is_some_and(|devices| devices.is_empty()), |this| this.child(ui::hint_text("Using the system default.")))
            .when(unavailable, |this| this.child(ui::hint_text("Using the system default until the saved device returns.")))
    }

    fn audio_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.audio_ui.devices.is_none() && !self.audio_ui.loading_devices {
            self.load_devices(cx);
        }
        let audio = self.audio.clone();
        let mode = audio.transmit_mode;
        let in_voice = self.focused_snapshot().is_some_and(|s| s.channel_id.is_some());
        let preview = self.audio_ui.preview.as_ref().map(|p| p.state);
        let starting = self.audio_ui.preview_starting;
        let talking = self.audio_ui.talking;

        let devices = ui::card()
            .child(ui::settings_row(
                ui::card_title_icon("headphones", "Devices"),
                ui::button("refresh-devices", Variant::Outline, Size::Default)
                    .child("Refresh devices")
                    .on_click(cx.listener(|this, _, _, cx| this.load_devices(cx))),
            ))
            .child(self.device_field(true, cx))
            .child(self.slider_control(SliderKind::InputLevel, "Input level (%)", cx))
            .child(self.device_field(false, cx))
            .child(self.slider_control(SliderKind::OutputLevel, "Output level (%)", cx));

        let mode_select = self.dropdown(
            "input-mode",
            mode.label(),
            InputMode::ALL.iter().map(|m| (SharedString::from(m.label()), false)).collect(),
            |this, index, cx| this.update_audio(true, |audio| audio.transmit_mode = InputMode::ALL[index], cx),
            cx,
        );
        let live_level = |state: PreviewState| format!("Live {}%", (state.level * 100.).round() as u32);
        let reading = |open: bool, left: String, right: &'static str| {
            div()
                .flex()
                .flex_wrap()
                .justify_between()
                .gap(px(12.))
                .text_size(text_small())
                .child(div().flex().items_center().gap(px(6.)).child(ui::live_dot(open)).child(left))
                .child(right)
        };
        let mut transmission = ui::card()
            .child(ui::settings_row(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .flex_1()
                    .min_w(px(200.))
                    .child(ui::card_title_icon("radio", "Transmission"))
                    .when(in_voice, |this| this.child(ui::hint_text("Your voice channel microphone is muted during the preview."))),
                ui::button_with("listen", Variant::Outline, Some("audio-lines"), if preview.is_some() { "Stop listening" } else { "Listen to microphone" })
                    .when(starting, |this| this.opacity(0.5))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_preview(cx))),
            ))
            .when_some(self.audio_ui.preview_error.clone(), |this, error| this.child(ui::form_error(error)))
            .child(ui::field("Input mode", mode_select));
        match mode {
            InputMode::PushToTalk | InputMode::ToggleToTalk => {
                transmission = transmission
                    .child(ui::settings_row(
                        ui::hint_text(if mode == InputMode::PushToTalk { "Hold the shortcut to transmit." } else { "Press once to transmit and again to stop." }).flex_1(),
                        ui::button_with("configure-shortcut", Variant::Outline, Some("keyboard"), "Configure talk shortcut")
                            .on_click(cx.listener(|this, _, _, cx| this.go(Route::Settings(SettingsPage::Shortcuts), cx))),
                    ))
                    .child(ui::hint_text(format!("Talk shortcut: {}. It works while Korero.chat is the focused window.", audio.talk_shortcut.label())))
                    .when(talking, |this| this.child(ui::form_status("Transmitting microphone audio")));
            }
            InputMode::Activity => {
                let threshold = audio.activity_threshold;
                transmission = transmission
                    .child(self.slider_control(SliderKind::ActivityThreshold, "Microphone activation level (%)", cx))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(14.))
                            .text_size(text_caption())
                            .text_color(muted_foreground())
                            .child(div().flex().items_center().gap(px(6.)).child(ui::live_dot(false)).child(format!("Cut off below {threshold}%")))
                            .child(div().flex().items_center().gap(px(6.)).child(ui::live_dot(true)).child(format!("Transmitting above {threshold}%"))),
                    )
                    .child(match preview {
                        Some(state) => reading(state.open, live_level(state), if state.open { "Voice activity open" } else { "Voice activity closed" }).into_any_element(),
                        None => ui::hint_text("Use “Listen to microphone” above to preview your live level on the bar.").into_any_element(),
                    });
            }
            InputMode::Automatic => {
                transmission = transmission.child(ui::hint_text("Adjusts when your microphone starts and stops transmitting as background noise changes."));
            }
            InputMode::Open => {}
        }
        if matches!(mode, InputMode::Activity | InputMode::Automatic) {
            transmission = transmission
                .child(self.slider_control(SliderKind::ActivityHold, "Voice activity hold", cx))
                .child(ui::hint_text("Keep transmitting briefly after your level falls below the activation threshold."));
        }
        if let Some(state) = preview.filter(|_| mode != InputMode::Activity) {
            let status = match mode {
                InputMode::Open => "Open microphone · transmitting",
                InputMode::Automatic if state.open => "Transmitting microphone audio",
                InputMode::Automatic => "Waiting for voice",
                _ if state.open => "Talk control active · transmitting",
                _ => "Talk control inactive · cutoff",
            };
            transmission = transmission
                .child(reading(state.open, live_level(state), status))
                .child(ui::meter(state.level, state.open));
        }

        let mut processing = ui::card()
            .child(ui::card_title_icon("sliders-horizontal", "Processing"))
            .child(self.audio_check("audio-gate", "Noise gate", audio.noise_gate, |a, v| a.noise_gate = v, cx))
            .child(ui::hint_text("Turn down quiet sounds between words, even when the microphone is open."));
        if audio.noise_gate {
            processing = processing
                .child(self.slider_control(SliderKind::GateThreshold, "Gate threshold", cx))
                .child(ui::hint_text("Raise the threshold until background sounds stay below it and speech still opens the gate."))
                .child(self.slider_control(SliderKind::GateAttenuation, "Closed attenuation", cx))
                .child(ui::hint_text("Higher attenuation makes the background quieter when the gate closes."))
                .child(self.slider_control(SliderKind::GateHold, "Gate hold", cx))
                .child(ui::hint_text("Keep the gate open through short pauses in speech."));
        }
        processing = processing
            .child(self.audio_check("audio-noise", "Noise suppression", audio.noise_suppression, |a, v| a.noise_suppression = v, cx))
            .child(ui::hint_text("Reduce steady background noise in the microphone signal."))
            .child(self.audio_check("audio-agc", "Automatic gain control", audio.automatic_gain, |a, v| a.automatic_gain = v, cx))
            .child(ui::hint_text("Adjust the microphone signal when your voice gets louder or quieter."))
            .child(self.audio_check("audio-echo", "Echo cancellation", audio.echo_cancellation, |a, v| a.echo_cancellation = v, cx))
            .child(ui::hint_text("Reduce playback audio picked up by your microphone."));

        let mut cards = Vec::new();
        if !crate::state::voice::AVAILABLE {
            cards.push(ui::notice(None, "This build has no voice support, so these settings have no effect.").into_any_element());
        }
        cards.extend([
            devices.into_any_element(),
            transmission.into_any_element(),
            processing.into_any_element(),
            ui::card()
                .child(ui::card_title_icon("gamepad-2", "Game audio"))
                .child(ui::hint_text(
                    "Sounds from games in voice channels. This only changes what you hear on this device; voice, member volumes and app sounds are not affected.",
                ))
                .child(ui::slider_field("Game volume", "70%", 0.7))
                .child(self.check("audio.mute-games", "Mute game sounds", cx))
                .into_any_element(),
        ]);
        settings_pane("headphones", "Audio", None, cards)
    }

    /// The Account page. Live mode shows the focused server's profile and sessions; demo mode
    /// keeps the sample page.
    fn account_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.live.is_none() {
            return self.demo_account_page().into_any_element();
        }
        self.sync_account_page(cx);
        let Some(display_name) = self.focused_snapshot().map(|s| s.account.display_name.clone()) else {
            return settings_pane(
                "user-round",
                "Account",
                None,
                vec![ui::notice(None, "Connect to a voice server to manage your profile and sessions there.").into_any_element()],
            )
            .into_any_element();
        };
        let page = &self.live.as_ref().unwrap().account;
        let server = self.server_name();
        let draft = self.field_text(crate::app::TextField::ProfileName);
        let can_save = !page.saving && !draft.trim().is_empty() && draft.trim() != display_name;

        let profile = ui::card()
            .child(ui::settings_row(
                ui::heading("Server profile", server.clone()),
                ui::button_with("disconnect", Variant::Outline, Some("arrow-down-left"), "Disconnect").on_click(cx.listener(|this, _, _, cx| {
                    let index = this.focused_server;
                    this.disconnect_server(index, cx);
                })),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(px(8.))
                    .child(div().flex_1().min_w(px(240.)).child(ui::field(
                        "Display name",
                        self.form_input(crate::app::TextField::ProfileName, "profile-name", "", cx),
                    )))
                    .child(
                        ui::button("save-name", Variant::Default, Size::Default)
                            .when(!can_save, |this| this.opacity(0.5))
                            .child(if page.saving { "Saving…" } else { "Save name" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if can_save {
                                    this.save_display_name(cx);
                                }
                            })),
                    ),
            )
            .when_some(page.status.clone(), |this, status| this.child(ui::form_status(status)))
            .when_some(page.error.clone(), |this, error| this.child(ui::form_error(error)));

        let busy = page.loading || page.revoke.is_some();
        let mut sessions = ui::card().child(ui::settings_row(
            ui::heading("Server sessions", server),
            ui::button("sessions-refresh", Variant::Outline, Size::Default)
                .when(busy, |this| this.opacity(0.5))
                .child("Refresh")
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !busy {
                        this.load_sessions(cx);
                    }
                })),
        ));
        if page.loading {
            sessions = sessions.child(ui::hint_text("Loading sessions…"));
        } else if let Some(error) = page.load_error.clone() {
            sessions = sessions.child(ui::form_error(error));
        } else if page.sessions.is_empty() {
            sessions = sessions.child(ui::hint_text("No active sessions."));
        } else {
            sessions = sessions.children(page.sessions.iter().enumerate().map(|(index, session)| {
                let target = session.clone();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .pt(px(12.))
                    .border_t_1()
                    .border_color(border())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap(px(2.))
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(12.))
                                    .child(div().font_weight(FontWeight::SEMIBOLD).child(session.device_name.clone()))
                                    .when(session.current, |this| this.child(ui::hint_text("Current session"))),
                            )
                            .child(ui::hint_text(format!("Last active {}", crate::state::account::format_time(session.last_active))))
                            .child(ui::hint_text(format!("Signed in {}", crate::state::account::format_time(session.created_at)))),
                    )
                    .child(
                        ui::button(("revoke", index), Variant::Outline, Size::Default)
                            .flex_none()
                            .child("Revoke")
                            .on_click(cx.listener(move |this, _, _, cx| this.choose_revoke(Some(target.clone()), cx))),
                    )
            }));
        }
        if page.revoked {
            sessions = sessions.child(ui::form_status("Session revoked."));
        }

        settings_pane("user-round", "Account", None, vec![profile.into_any_element(), sessions.into_any_element()]).into_any_element()
    }

    fn demo_account_page(&mut self) -> impl IntoElement {
        let sessions = [
            ("Korero.chat desktop · Linux", "Signed in 2 Dec · Current session", true),
            ("Firefox · Windows", "Signed in 18 Nov · Last active yesterday", false),
            ("Korero.chat · Android", "Signed in 3 Oct · Last active 4 Dec", false),
        ];
        settings_pane(
            "user-round",
            "Account",
            None,
            vec![
                ui::card()
                    .child(ui::settings_row(
                        ui::heading("Hosted account", "ward · id.korero.chat"),
                        ui::button_with("sign-out", Variant::Outline, Some("log-out"), "Sign out"),
                    ))
                    .into_any_element(),
                ui::card()
                    .child(ui::settings_row(
                        ui::heading("Recovery code", "Save a recovery code so you can reset your account password."),
                        ui::button("recovery", Variant::Outline, Size::Default).child("Create recovery code"),
                    ))
                    .into_any_element(),
                ui::card()
                    .child(ui::settings_row(
                        ui::heading("Server profile", self.server_name()),
                        ui::button_with("disconnect", Variant::Outline, Some("arrow-down-left"), "Disconnect"),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_end()
                            .gap(px(8.))
                            .child(div().flex_1().min_w(px(240.)).child(ui::field("Display name", ui::input("Ward", ""))))
                            .child(ui::button("save-name", Variant::Default, Size::Default).child("Save name")),
                    )
                    .into_any_element(),
                ui::card()
                    .child(ui::heading("Profile picture", "PNG, JPEG, or WebP up to 10 MiB. Drag and zoom to crop a square."))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(ui::avatar("Ward", 64., false, false))
                            .child(ui::button_with("upload-picture", Variant::Outline, Some("upload"), "Upload picture")),
                    )
                    .into_any_element(),
                ui::card()
                    .child(ui::card_title("Server sessions"))
                    .children(sessions.iter().enumerate().map(|(index, (device, detail, current))| {
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .py(px(8.))
                            .border_b_1()
                            .border_color(border())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .child(ui::heading_icon(if device.contains("Android") { "smartphone" } else { "server" }))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .flex()
                                                    .gap(px(6.))
                                                    .items_center()
                                                    .child(div().font_weight(FontWeight::SEMIBOLD).child(*device))
                                                    .when(*current, |this| this.child(ui::badge("Current session", true))),
                                            )
                                            .child(ui::hint_text(*detail)),
                                    ),
                            )
                            .child(ui::button(("revoke", index), Variant::Outline, Size::Small).child("Revoke"))
                    }))
                    .into_any_element(),
            ],
        )
    }

    fn notifications_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let kind = |this: &mut Self, cx: &mut Context<Self>, icon: &str, title: &str, label: &str, hint: &str, key: &'static str, sound: &'static str| {
            ui::card()
                .child(ui::card_title_icon(icon, title.to_string()))
                .child(this.check(key, label.to_string(), cx))
                .child(ui::hint_text(hint.to_string()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .pl(px(28.))
                        .child(this.check(sound, "Play a sound", cx))
                        .child(this.check(
                            match key {
                                "notify.pokes" => "notify.pokes.system",
                                "notify.mentions" => "notify.mentions.system",
                                _ => "notify.dms.system",
                            },
                            "Show a system notification when Korero.chat is in the background",
                            cx,
                        )),
                )
                .into_any_element()
        };

        let pokes = kind(
            self,
            cx,
            "bell-ring",
            "Pokes",
            "Notify me when someone pokes me",
            "Turned off, pokes arrive silently but still appear in your direct message history.",
            "notify.pokes",
            "notify.pokes.sound",
        );
        let mentions = kind(
            self,
            cx,
            "megaphone",
            "Mentions",
            "Notify me when someone mentions me or my role",
            "Covers channel messages that mention you by name or through one of your roles.",
            "notify.mentions",
            "notify.mentions.sound",
        );
        let dms = kind(
            self,
            cx,
            "message-circle",
            "Direct messages",
            "Notify me about new direct messages",
            "Unread counts still update when these are off.",
            "notify.dms",
            "notify.dms.sound",
        );

        let sound_row = |index: usize, label: &str, source: &str| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .py(px(6.))
                .child(div().flex_1().min_w(px(200.)).text_size(text_small()).child(label.to_string()))
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(div().w(px(200.)).child(ui::select(("sound-source", index), source.to_string())))
                        .child(ui::icon_button(("sound-play", index), "play")),
                )
        };
        let groups: &[(&str, &[(&str, &str)])] = &[
            ("Chat", &[("Channel message", "Built-in sound"), ("Direct message", "Built-in sound"), ("Mention", "Custom Tone.js cue")]),
            (
                "Voice channels",
                &[("Joined a channel", "Built-in sound"), ("Someone joined your channel", "Spoken event (Kokoro)"), ("Someone left your channel", "Built-in sound")],
            ),
            ("Your status", &[("Mute", "Built-in sound"), ("Unmute", "Built-in sound"), ("Away", "MP3 file")]),
        ];
        let mut index = 0;
        let app_sounds = ui::card()
            .child(ui::heading(
                "App sounds",
                "Sounds for what happens in chat and voice. Turn any of them off, replace one with your own Tone.js cue or MP3 file, or have Kokoro say what happened.",
            ))
            .children(groups.iter().map(|(title, rows)| {
                div()
                    .flex()
                    .flex_col()
                    .child(div().pb(px(4.)).text_size(text_small()).font_weight(FontWeight::SEMIBOLD).text_color(muted_foreground()).child(*title))
                    .children(rows.iter().map(|(label, source)| {
                        index += 1;
                        sound_row(index, label, source)
                    }))
            }));

        settings_pane(
            "bell",
            "Notifications",
            None,
            vec![
                ui::card()
                    .child(ui::heading(
                        "On this device",
                        "Choose how Korero.chat gets your attention. These settings apply to every server on this device.",
                    ))
                    .child(self.check("notify.allow", "Allow notifications", cx))
                    .child(ui::hint_text(
                        "Turn off to silence pokes, mentions and direct messages at once. Your choices below are kept for when you turn it back on.",
                    ))
                    .child(self.check("notify.previews", "Show message text in system notifications", cx))
                    .child(ui::hint_text(
                        "Off by default. Direct messages are end-to-end encrypted, and previews show their text outside the app, such as on your lock screen.",
                    ))
                    .into_any_element(),
                ui::card()
                    .child(ui::card_title_icon("volume-2", "Sound volume"))
                    .child(ui::hint_text(
                        "Sets how loud every sound on this page plays, including custom cues and audio files. Go above 100% to make them louder than usual.",
                    ))
                    .child(ui::slider_field("Notification volume", "100%", 0.5))
                    .child(div().flex().child(ui::button_with("test-volume", Variant::Outline, Some("play"), "Test")))
                    .into_any_element(),
                pokes,
                mentions,
                dms,
                ui::card()
                    .child(ui::card_title("Muted people"))
                    .child(ui::hint_text("Nobody. Mute someone from a poke, or from their menu in the channel list."))
                    .into_any_element(),
                app_sounds.into_any_element(),
            ],
        )
    }

    fn speech_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.checks.contains("speech.enable");
        settings_pane(
            "audio-lines",
            "Speech",
            None,
            vec![
                ui::card()
                    .child(ui::heading("Read aloud", "Kokoro speaks text on this device. Nothing is sent to a server."))
                    .child(self.check("speech.enable", "Enable speech", cx))
                    .child(ui::hint_text("Downloads the voice model the first time you use it."))
                    .child(ui::select_field("voice", "Voice", "Heart (American English)"))
                    .child(ui::slider_field("Speed", "1.00×", 0.4))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(ui::button_with("speech-preview", Variant::Outline, Some("play"), "Preview").when(!enabled, |this| this.opacity(0.5)))
                            .child(ui::button_with("speech-stop", Variant::Ghost, Some("square"), "Stop")),
                    )
                    .child(ui::hint_text("Loading voice… 64%"))
                    .child(ui::progress(0.64))
                    .into_any_element(),
                ui::card()
                    .child(ui::card_title("Pokes"))
                    .child(self.check("speech.pokes", "Read pokes aloud", cx))
                    .child(ui::hint_text("Hear who poked you and their message."))
                    .into_any_element(),
                ui::card()
                    .child(ui::heading("Messages", "Read new messages aloud in the channels and conversations you choose."))
                    .child(self.check("speech.channel", "Read messages in the channel I’m viewing", cx))
                    .child(self.check("speech.dms", "Read direct messages", cx))
                    .into_any_element(),
            ],
        )
    }

    fn update_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        settings_pane(
            "arrow-down-to-line",
            "Update",
            None,
            vec![ui::card()
                .child(ui::hint_text("Installed version 0.42.0"))
                .child(self.check("update.auto", "Automatically install updates", cx))
                .child(ui::hint_text("Download updates in the background and install them when you quit Korero.chat."))
                .child(ui::notice(Some("circle-alert"), "Version 0.43.0 is ready to install."))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(ui::button("update-check", Variant::Outline, Size::Default).child("Check for updates"))
                        .child(ui::button("update-install", Variant::Default, Size::Default).child("Install and restart")),
                )
                .into_any_element()],
        )
    }
}

impl KoreroApp {
    /// The Shortcuts page. The talk shortcut is live; the voice control shortcuts aren't
    /// implemented yet and keep their sample keys.
    fn shortcuts_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let row = |label: &str, button: Stateful<Div>, clear: Stateful<Div>| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .py(px(6.))
                .border_b_1()
                .border_color(border())
                .child(div().font_weight(FontWeight::MEDIUM).child(label.to_string()))
                .child(div().flex().gap(px(4.)).child(button).child(clear))
        };
        let key_button = |index: usize, keys: &str| {
            ui::button(("shortcut", index), Variant::Outline, Size::Default)
                .min_w(px(140.))
                .font_family("monospace")
                .when(keys.is_empty(), |this| this.text_color(muted_foreground()))
                .child(if keys.is_empty() { "Not set".to_string() } else { keys.to_string() })
        };
        let clear_button = |index: usize| ui::button(("shortcut-clear", index), Variant::Ghost, Size::Icon).child(ui::icon("x", 16., muted_foreground()));
        let binding = |index: usize, label: &str, keys: &str| row(label, key_button(index, keys), clear_button(index));

        let capturing = self.audio_ui.capturing_shortcut;
        let talk_keys = if capturing { "Press a key…".to_owned() } else { self.audio.talk_shortcut.label() };
        let talk = row(
            "Talk shortcut",
            key_button(0, &talk_keys)
                .when(capturing, |this| this.border_color(primary()))
                .on_click(cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus);
                    this.capture_talk_shortcut(cx);
                })),
            // The talk shortcut can't be empty; clearing restores the default.
            clear_button(0).on_click(cx.listener(|this, _, _, cx| {
                this.audio_ui.capturing_shortcut = false;
                this.update_audio(true, |audio| audio.talk_shortcut = Default::default(), cx);
            })),
        );
        let talk_hint = if self.audio.transmit_mode.uses_talk_key() {
            format!("Used by {}. It works while Korero.chat is the focused window.", self.audio.transmit_mode.label())
        } else {
            "Select Push-to-talk or Toggle-to-talk in Audio settings to use this binding. It works while Korero.chat is the focused window.".to_owned()
        };
        settings_pane(
            "keyboard",
            "Shortcuts",
            None,
            vec![
                ui::hint_text(
                    "Select a shortcut button, then press a letter, number, function key, or Space. You can include modifiers. Press Escape to cancel.",
                )
                .into_any_element(),
                ui::card()
                    .gap(px(8.))
                    .child(ui::card_title("Transmission"))
                    .child(talk)
                    .child(ui::hint_text(talk_hint))
                    .child(binding(1, "Whisper shortcut", "F8"))
                    .into_any_element(),
                ui::card()
                    .gap(px(8.))
                    .child(ui::heading("Voice controls", "These shortcuts aren’t available in the native client yet."))
                    .child(binding(2, "Mute microphone", "Ctrl + Shift + M"))
                    .child(binding(3, "Deafen", "Ctrl + Shift + D"))
                    .child(binding(4, "Mark as AFK", ""))
                    .child(binding(5, "Leave voice", ""))
                    .into_any_element(),
            ],
        )
    }
}

fn identity_page() -> impl IntoElement {
    settings_pane(
        "fingerprint",
        "Identity",
        None,
        vec![
            ui::card()
                .child(ui::heading("ward", "Hosted by id.korero.chat"))
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Ed25519 public key"))
                .child(ui::key_display("MCowBQYDK2VwAyEAq4n9Ls0xF6tW2pB7cR1yD8eH3uJ5kM9vN2zQ4aX0sYc="))
                .into_any_element(),
            ui::card()
                .child(ui::heading(
                    "Link a phone",
                    "Sign in on another device without your password. Scan a QR code, then enter the link code shown with it.",
                ))
                .child(div().flex().child(ui::button_with("link-phone", Variant::Default, Some("smartphone"), "Show link code")))
                .into_any_element(),
            ui::card()
                .child(ui::heading("Encrypted backup", "Download your private key, encrypted with a passphrase of at least 12 characters."))
                .child(ui::field("Passphrase", ui::password_input(0)))
                .child(div().flex().child(ui::button("export", Variant::Outline, Size::Default).opacity(0.5).child("Export identity")))
                .into_any_element(),
            ui::card()
                .child(ui::heading("Account provider", "Move your identity and saved servers to a different provider."))
                .child(div().flex().child(ui::button("transfer", Variant::Outline, Size::Default).child("Transfer to another provider")))
                .into_any_element(),
        ],
    )
}
