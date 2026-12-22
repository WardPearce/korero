//! `routes/settings/shortcuts/+page.svelte`: the talk and whisper shortcuts, and the voice
//! control shortcuts.

use crate::i18n::{t, t_with};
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
        let text = if capturing { t("native.settings.shortcuts.pressKeys").to_owned() } else { binding.clone().unwrap_or_else(|| t("native.settings.shortcuts.notSet").to_owned()) };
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
                            .tooltip(t_with("settings.shortcuts.clear", &[("action", &action.label().to_lowercase())]))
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
            div().child(Hint::new(t_with("native.settings.shortcuts.usedBy", &[("transmitMode", &self.audio.transmit_mode.label())])))
        } else {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(space::XS)
                .text_size(text_small())
                .text_color(muted_foreground())
                .child(t("settings.shortcuts.talkModeBefore"))
                .child(
                    Button::new("shortcuts-audio-link")
                        .link()
                        .label(t("native.settings.shortcuts.audioSettings"))
                        .h_auto()
                        .on_click(cx.listener(|this, _, _, cx| this.go(Route::Settings(SettingsPage::Audio), cx))),
                )
                .child(t("settings.shortcuts.talkModeAfter"))
        };
        let voice_hint = if global {
            t("settings.shortcuts.globalHint")
        } else {
            t("settings.shortcuts.voiceHint")
        };

        Page::new("keyboard", t("settings.shortcuts.title"))
            .id("shortcuts-content")
            .child(Hint::new(
                t("settings.shortcuts.hint"),
            ))
            .when_some(self.keys.error.clone(), |this, error| this.child(FormError::new(error)))
            .when_some(self.keys.global_error.clone().filter(|_| crate::global_keys::supported()), |this, error| {
                this.child(Notice::new(t_with("native.settings.shortcuts.shortcutsOnlyWorkWhileKorero", &[("error", &error)])).icon("circle-alert"))
            })
            .child(
                Card::new()
                    .gap(space::MD)
                    .child(CardTitle::new(t("settings.shortcuts.transmission")))
                    .child(self.shortcut_row(Action::Talk, cx))
                    .child(talk_hint)
                    .child(self.shortcut_row(Action::Whisper, cx))
                    .child(Hint::new(t("native.settings.shortcuts.whisperingIsntAvailableInNative"))),
            )
            .child(
                Card::new().gap(space::MD).child(Heading::new(t("native.settings.shortcuts.voiceControls")).hint(voice_hint)).children(Action::groups().into_iter().map(|(symbol, title, actions)| {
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
                                .child(icon(symbol, 14., muted_foreground()))
                                .child(title),
                        )
                        .children(actions.iter().map(|action| self.shortcut_row(*action, cx)))
                })),
            )
    }
}
