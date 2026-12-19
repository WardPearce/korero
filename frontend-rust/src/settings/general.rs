//! `routes/settings/general/+page.svelte`: language, clock, screen share fullscreen and startup.

use crate::i18n::t;
use gpui::{prelude::*, Context, IntoElement};

use crate::app::KoreroApp;
use crate::components::{Card, Checkbox, Heading, Hint, Notice, Page};

impl KoreroApp {
    pub(super) fn general_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        Page::new("settings", t("settings.general.title"))
            .id("general-content")
            .child(
                Card::new()
                    .child(Heading::new(t("settings.general.languageHeading")).hint(t("settings.general.languageHint")))
                    .child(self.pref_select("language", t("settings.general.languageLabel"), |p| p.language, |p, v| p.language = v, cx))
                    .child(Hint::new(t("native.settings.general.koreroChatIsOnlyAvailable"))),
            )
            .child(
                Card::new()
                    .child(Heading::new(t("settings.general.timeFormatHeading")).hint(t("settings.general.timeFormatHint")))
                    .child(self.pref_select("time-format", t("settings.general.timeFormatLabel"), |p| p.clock, |p, v| p.clock = v, cx)),
            )
            .child(
                Card::new()
                    .child(Heading::new(t("settings.general.screenFullscreenHeading")).hint(t("settings.general.screenFullscreenHint")))
                    .child(self.pref_select("fullscreen", t("settings.general.screenFullscreenLabel"), |p| p.fullscreen, |p, v| p.fullscreen = v, cx)),
            )
            .child(
                Card::new()
                    .child(Heading::new(t("settings.general.startupHeading")).hint(t("settings.general.startupHint")))
                    .child(
                        Checkbox::new("general-boot", t("settings.general.startOnBoot"), self.autostart)
                            .disabled(!crate::autostart::supported())
                            .on_toggle(cx.listener(|this, checked: &bool, _, cx| this.set_autostart(*checked, cx))),
                    )
                    .when_some(self.autostart_error.clone(), |card, error| card.child(Notice::new(error).icon("circle-alert"))),
            )
    }

    /// Adds or removes the OS sign-in entry, then reads it back so the box shows the real state.
    fn set_autostart(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.live.is_none() {
            self.autostart = enabled;
        } else {
            self.autostart_error = crate::autostart::set(enabled).err();
            self.autostart = crate::autostart::enabled();
        }
        cx.notify();
    }
}
