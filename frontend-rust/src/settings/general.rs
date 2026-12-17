//! `routes/settings/general/+page.svelte`: language, clock, screen share fullscreen and startup.

use gpui::{prelude::*, Context, IntoElement};

use crate::app::KoreroApp;
use crate::components::{Card, Heading, Hint, Page};

impl KoreroApp {
    pub(super) fn general_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        Page::new("settings", "General")
            .id("general-content")
            .child(
                Card::new()
                    .child(Heading::new("Language").hint("Choose the language Korero.chat uses on this device."))
                    .child(self.pref_select("language", "Display language", |p| p.language, |p, v| p.language = v, cx))
                    .child(Hint::new("Korero.chat is only available in English so far.")),
            )
            .child(
                Card::new()
                    .child(Heading::new("Time format").hint("Choose how times are shown on chat messages and elsewhere in Korero.chat."))
                    .child(self.pref_select("time-format", "Clock", |p| p.clock, |p, v| p.clock = v, cx)),
            )
            .child(
                Card::new()
                    .child(Heading::new("Screen share fullscreen").hint("Choose what fullscreen fills when you watch a screen share."))
                    .child(self.pref_select("fullscreen", "Fullscreen fills", |p| p.fullscreen, |p, v| p.fullscreen = v, cx)),
            )
            .child(
                Card::new()
                    .child(Heading::new("Startup").hint("Launch Korero.chat automatically when you sign in to this computer."))
                    .child(self.check("general.boot", "Start Korero.chat on boot", cx)),
            )
    }
}
