//! `routes/settings/shortcuts/+page.svelte`: the talk and whisper shortcuts, and the voice
//! control shortcuts.

use gpui::{div, prelude::*, px, Context, Div, FontWeight, IntoElement};

use crate::app::{KoreroApp, Route, SettingsPage};
use crate::components::{icon, Button, Card, CardTitle, FormError, Heading, Hint, IconButton, Notice, Page};
use crate::state::shortcuts::Action;
use crate::theme::*;

impl KoreroApp {
    /// One binding: its label, the button that records a new one, and the clear button.
    fn shortcut_row(&self, action: Action, cx: &mut Context<Self>) -> Div {
        let capturing = self.keys.capturing == Some(action);
        let binding = self.shortcut(action).map(|shortcut| shortcut.label());
        let text = if capturing { "Press keys…".to_owned() } else { binding.clone().unwrap_or_else(|| "Not set".to_owned()) };
        let index = action as usize;
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(space::MD)
            .py(space::SM)
            .child(div().font_weight(FontWeight::MEDIUM).child(action.label()))
            .child(
                div()
                    .flex()
                    .gap(space::XS)
                    .child(
                        Button::new(("shortcut", index))
                            .label(text)
                            .min_w(px(140.))
                            .font_family(MONO_FAMILY)
                            .selected(capturing)
                            .when(binding.is_none() && !capturing, |this| this.text_color(muted_foreground()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                window.focus(&this.focus, cx);
                                this.capture_shortcut(action, cx);
                            })),
                    )
                    .child(
                        IconButton::new(("shortcut-clear", index), "x")
                            .ghost()
                            .tooltip(format!("Clear {} shortcut", action.label().to_lowercase()))
                            .disabled(binding.is_none() || (action == Action::Talk && self.audio.talk_shortcut == crate::state::shortcuts::Shortcut::default_talk()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.keys.capturing = None;
                                this.set_shortcut(action, None, cx);
                            })),
                    ),
            )
    }

    pub(super) fn shortcuts_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let global = self.keys.global_active();
        let talk_hint = if self.audio.transmit_mode.uses_talk_key() {
            div().child(Hint::new(format!("Used by {}.", self.audio.transmit_mode.label())))
        } else {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(space::XS)
                .text_size(text_small())
                .text_color(muted_foreground())
                .child("Select Push-to-talk or Toggle-to-talk in")
                .child(
                    Button::new("shortcuts-audio-link")
                        .link()
                        .label("Audio settings")
                        .h_auto()
                        .on_click(cx.listener(|this, _, _, cx| this.go(Route::Settings(SettingsPage::Audio), cx))),
                )
                .child("to use this binding.")
        };
        let voice_hint = if global {
            "These shortcuts work while you’re in a voice channel, even when other apps are focused."
        } else {
            "These shortcuts work while Korero.chat is focused and you’re in a voice channel."
        };

        Page::new("keyboard", "Shortcuts")
            .id("shortcuts-content")
            .child(Hint::new(
                "Select a shortcut button, then press any key or mouse side button, or a combination of up to three keys such as Ctrl + Shift + L. To use a modifier on its own, such as Right Ctrl, press and release it. Press Escape to cancel. Shortcuts never stop keys from reaching other apps.",
            ))
            .when_some(self.keys.error.clone(), |this, error| this.child(FormError::new(error)))
            .when_some(self.keys.global_error.clone().filter(|_| crate::global_keys::supported()), |this, error| {
                this.child(Notice::new(format!("Shortcuts only work while Korero.chat is focused: {error}")).icon("circle-alert"))
            })
            .child(
                Card::new()
                    .gap(space::MD)
                    .child(CardTitle::new("Transmission"))
                    .child(self.shortcut_row(Action::Talk, cx))
                    .child(talk_hint)
                    .child(self.shortcut_row(Action::Whisper, cx))
                    .child(Hint::new("Whispering isn’t available in the native client yet, so this binding is saved for later.")),
            )
            .child(
                Card::new().gap(space::MD).child(Heading::new("Voice controls").hint(voice_hint)).children(Action::groups().into_iter().map(|(title, actions)| {
                    div()
                        .flex()
                        .flex_col()
                        .pt(space::SM)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(space::SM)
                                .pb(space::XS)
                                .text_size(text_small())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(muted_foreground())
                                .child(icon(
                                    match title {
                                        "Microphone" => "mic",
                                        "Playback" => "headphones",
                                        _ => "moon",
                                    },
                                    14.,
                                    muted_foreground(),
                                ))
                                .child(title),
                        )
                        .children(actions.into_iter().map(|action| self.shortcut_row(action, cx)))
                })),
            )
    }
}
