//! `routes/settings/audio/+page.svelte`: devices, transmission, processing and game audio.

use gpui::{div, prelude::*, px, Context, Div, IntoElement, SharedString};

use crate::app::{KoreroApp, Route, SettingsPage, SliderKind};
use crate::components::{live_dot, Button, Card, CardTitle, Checkbox, Field, FormError, FormStatus, Hint, Meter, Notice, Page, Select, SelectOption, SettingsRow};
use crate::state::audio_prefs::{AudioPreferences, InputMode};
use crate::state::voice::PreviewState;
use crate::theme::*;

impl KoreroApp {
    /// A checkbox bound to an audio preference.
    fn audio_check(&self, id: &'static str, label: &'static str, checked: bool, set: fn(&mut AudioPreferences, bool), cx: &mut Context<Self>) -> Checkbox {
        Checkbox::new(id, label, checked).on_toggle(cx.listener(move |this, checked: &bool, _, cx| {
            let checked = *checked;
            this.update_audio(true, |audio| set(audio, checked), cx)
        }))
    }

    /// `AudioDeviceFields`' device select: "System default", the saved device if it's gone, then
    /// every device the platform lists.
    pub(crate) fn device_field(&mut self, input: bool, cx: &mut Context<Self>) -> Div {
        let saved = if input { self.audio.input.as_str() } else { self.audio.output.as_str() };
        let listed = self.audio_ui.devices.as_ref().map(|(inputs, outputs)| if input { inputs } else { outputs });
        let selected = listed.and_then(|devices| {
            devices.iter().find(|device| device.value == saved)
                .or_else(|| devices.iter().find(|device| device.name == saved))
        });
        let unavailable = !saved.is_empty() && listed.is_some() && selected.is_none();
        let mut options = vec![SelectOption::new("System default")];
        let mut values: Vec<String> = vec![String::new()];
        if unavailable {
            options.push(SelectOption::new("Saved device unavailable").disabled(true));
            values.push(saved.to_owned());
        }
        let mut seen = Vec::new();
        for device in listed.into_iter().flatten() {
            let name = device.name.as_str();
            // `audio.devices.duplicate`: "Name (2)".
            let count = seen.iter().filter(|n| **n == name).count();
            seen.push(name);
            options.push(SelectOption::new(if count == 0 { SharedString::from(device.name.clone()) } else { format!("{name} ({})", count + 1).into() }));
            values.push(device.value.clone());
        }
        let selected_value = selected.map_or(saved, |device| device.value.as_str());
        let index = values.iter().position(|value| value == selected_value);
        let id = if input { "mic-device" } else { "out-device" };
        let select = Select::new(id, options).selected(index).on_select(cx.listener(move |this, index: &usize, _, cx| {
            let value = values[*index].clone();
            this.update_audio(true, |audio| if input { audio.input = value } else { audio.output = value }, cx);
        }));
        div()
            .flex()
            .flex_col()
            .gap(space::XS)
            .child(Field::new(if input { "Microphone device" } else { "Playback device" }, select))
            .when(listed.as_ref().is_some_and(|devices| devices.is_empty()), |this| this.child(Hint::new("Using the system default.")))
            .when(unavailable, |this| this.child(Hint::new("Using the system default until the saved device returns.")))
    }

    pub(super) fn audio_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.audio_ui.devices.is_none() && !self.audio_ui.loading_devices {
            self.load_devices(cx);
        }
        let audio = self.audio.clone();
        let mode = audio.transmit_mode;
        let in_voice = self.focused_snapshot().is_some_and(|s| s.channel_id.is_some());
        let preview = self.audio_ui.preview.as_ref().map(|p| p.state);
        let starting = self.audio_ui.preview_starting;
        let talking = self.audio_ui.talking;

        let devices = Card::new()
            .child(SettingsRow::new(
                CardTitle::new("Devices").icon("headphones"),
                Button::new("refresh-devices").label("Refresh devices").on_click(cx.listener(|this, _, _, cx| this.load_devices(cx))),
            ))
            .child(self.device_field(true, cx))
            .child(self.slider_control(SliderKind::InputLevel, "Input level (%)", cx))
            .child(self.device_field(false, cx))
            .child(self.slider_control(SliderKind::OutputLevel, "Output level (%)", cx));

        let mode_select = Select::new("input-mode", InputMode::ALL.iter().map(|m| m.label()))
            .selected(InputMode::ALL.iter().position(|m| *m == mode))
            .on_select(cx.listener(|this, index: &usize, _, cx| {
                let mode = InputMode::ALL[*index];
                this.update_audio(true, |audio| audio.transmit_mode = mode, cx)
            }));
        let live_level = |state: PreviewState| format!("Live {}%", (state.level * 100.).round() as u32);
        let reading = |open: bool, left: String, right: &'static str| {
            div()
                .flex()
                .flex_wrap()
                .justify_between()
                .gap(space::LG)
                .text_size(text_small())
                .child(div().flex().items_center().gap(space::SM).child(live_dot(open)).child(left))
                .child(right)
        };
        let mut transmission = Card::new()
            .child(SettingsRow::new(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::XS)
                    .flex_1()
                    .min_w(px(200.))
                    .child(CardTitle::new("Transmission").icon("radio"))
                    .when(in_voice, |this| this.child(Hint::new("Your voice channel microphone is muted during the preview."))),
                Button::new("listen")
                    .icon("audio-lines")
                    .label(if preview.is_some() { "Stop listening" } else { "Listen to microphone" })
                    .disabled(starting)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_preview(cx))),
            ))
            .when_some(self.audio_ui.preview_error.clone(), |this, error| this.child(FormError::new(error)))
            .child(Field::new("Input mode", mode_select));
        match mode {
            InputMode::PushToTalk | InputMode::ToggleToTalk => {
                transmission = transmission
                    .child(SettingsRow::new(
                        Hint::new(if mode == InputMode::PushToTalk { "Hold the shortcut to transmit." } else { "Press once to transmit and again to stop." }).flex_1(),
                        Button::new("configure-shortcut")
                            .icon("keyboard")
                            .label("Configure talk shortcut")
                            .on_click(cx.listener(|this, _, _, cx| this.go(Route::Settings(SettingsPage::Shortcuts), cx))),
                    ))
                    .child(Hint::new(format!("Talk shortcut: {}.", audio.talk_shortcut.label())))
                    .when(talking, |this| this.child(FormStatus::new("Transmitting microphone audio")));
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
                            .child(div().flex().items_center().gap(space::SM).child(live_dot(false)).child(format!("Cut off below {threshold}%")))
                            .child(div().flex().items_center().gap(space::SM).child(live_dot(true)).child(format!("Transmitting above {threshold}%"))),
                    )
                    .child(match preview {
                        Some(state) => reading(state.open, live_level(state), if state.open { "Voice activity open" } else { "Voice activity closed" }).into_any_element(),
                        None => Hint::new("Use “Listen to microphone” above to preview your live level on the bar.").into_any_element(),
                    });
            }
            InputMode::Automatic => {
                transmission = transmission.child(Hint::new("Adjusts when your microphone starts and stops transmitting as background noise changes."));
            }
            InputMode::Open => {}
        }
        if matches!(mode, InputMode::Activity | InputMode::Automatic) {
            transmission = transmission
                .child(self.slider_control(SliderKind::ActivityHold, "Voice activity hold", cx))
                .child(Hint::new("Keep transmitting briefly after your level falls below the activation threshold."));
        }
        if let Some(state) = preview.filter(|_| mode != InputMode::Activity) {
            let status = match mode {
                InputMode::Open => "Open microphone · transmitting",
                InputMode::Automatic if state.open => "Transmitting microphone audio",
                InputMode::Automatic => "Waiting for voice",
                _ if state.open => "Talk control active · transmitting",
                _ => "Talk control inactive · cutoff",
            };
            transmission = transmission.child(reading(state.open, live_level(state), status)).child(Meter { level: state.level, active: state.open });
        }

        let mut processing = Card::new()
            .child(CardTitle::new("Processing").icon("sliders-horizontal"))
            .child(self.audio_check("audio-gate", "Noise gate", audio.noise_gate, |a, v| a.noise_gate = v, cx))
            .child(Hint::new("Turn down quiet sounds between words, even when the microphone is open."));
        if audio.noise_gate {
            processing = processing
                .child(self.slider_control(SliderKind::GateThreshold, "Gate threshold", cx))
                .child(Hint::new("Raise the threshold until background sounds stay below it and speech still opens the gate."))
                .child(self.slider_control(SliderKind::GateAttenuation, "Closed attenuation", cx))
                .child(Hint::new("Higher attenuation makes the background quieter when the gate closes."))
                .child(self.slider_control(SliderKind::GateHold, "Gate hold", cx))
                .child(Hint::new("Keep the gate open through short pauses in speech."));
        }
        processing = processing
            .child(self.audio_check("audio-noise", "Noise suppression", audio.noise_suppression, |a, v| a.noise_suppression = v, cx))
            .child(Hint::new("Reduce steady background noise in the microphone signal."))
            .child(self.audio_check("audio-agc", "Automatic gain control", audio.automatic_gain, |a, v| a.automatic_gain = v, cx))
            .child(Hint::new("Adjust the microphone signal when your voice gets louder or quieter."))
            .child(self.audio_check("audio-echo", "Echo cancellation", audio.echo_cancellation, |a, v| a.echo_cancellation = v, cx))
            .child(Hint::new("Reduce playback audio picked up by your microphone."));

        Page::new("headphones", "Audio")
            .id("audio-content")
            .when(!crate::state::voice::AVAILABLE, |this| this.child(Notice::new("This build has no voice support, so these settings have no effect.")))
            .child(devices)
            .child(transmission)
            .child(processing)
    }
}
