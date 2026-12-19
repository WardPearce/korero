//! `routes/settings/chat/+page.svelte`: how messages look, and typing indicators.

use crate::i18n::t;
use gpui::{div, prelude::*, Context, FontWeight, IntoElement};

use crate::app::KoreroApp;
use crate::components::{Avatar, Button, Card, CardTitle, Heading, Hint, Page, SettingsRow};
use crate::state::prefs::Density;
use crate::theme::*;

/// The Chat page's checkboxes and their defaults, for "Reset".
const DISPLAY_DEFAULTS: [(&str, bool); 4] = [("chat.avatars", true), ("chat.timestamps", true), ("chat.group", true), ("chat.preview", true)];

impl KoreroApp {
    pub(super) fn chat_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = self.prefs.density == Density::Compact;
        let changed = compact || DISPLAY_DEFAULTS.iter().any(|(key, on)| self.checks.contains(key) != *on);
        let time = self.prefs.clock.format("9:41 AM");
        let preview = div()
            .flex()
            .flex_col()
            .gap(space::MD)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(t("settings.notifications.customSounds.preview")))
            .child(
                div().rounded(radius_md()).border_1().border_color(border()).bg(background()).py(space::MD).child(
                    div()
                        .flex()
                        .gap(space::CONTROL_X)
                        .px(space::LG)
                        .py(if compact { space::XXS } else { space::SM })
                        .when(self.checks.contains("chat.avatars"), |this| this.child(Avatar::new("Aroha Ngata").size(if compact { 24. } else { 32. })))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(space::MD)
                                        .child(div().font_weight(FontWeight::BOLD).child("Aroha Ngata"))
                                        .when(self.checks.contains("chat.timestamps"), |this| {
                                            this.child(div().text_size(text_caption()).text_color(muted_foreground()).child(time))
                                        }),
                                )
                                .child(t("settings.appearance.sampleMessage"))
                                .child("Bringing snacks."),
                        ),
                ),
            );

        Page::new("message-circle", t("settings.chat.title"))
            .id("chat-settings-content")
            .child(
                Card::new()
                    .child(SettingsRow::new(
                        Heading::new(t("native.settings.chat.display")).hint(t("native.settings.chat.chooseHowChatMessagesLook")),
                        Button::new("chat-reset").label(t("native.settings.chat.reset")).disabled(!changed).on_click(cx.listener(|this, _, _, cx| {
                            for (key, on) in DISPLAY_DEFAULTS {
                                if on {
                                    this.checks.insert(key);
                                } else {
                                    this.checks.remove(key);
                                }
                            }
                            this.update_prefs(|prefs| prefs.density = Density::Comfortable, cx);
                        })),
                    ))
                    .child(self.pref_select("density", t("settings.appearance.densityLabel"), |p| p.density, |p, v| p.density = v, cx))
                    .child(self.check("chat.avatars", t("settings.chat.showAvatars"), cx))
                    .child(self.check("chat.timestamps", t("settings.chat.showTimestamps"), cx))
                    .child(self.check("chat.group", t("settings.chat.groupMessages"), cx))
                    .child(Hint::new(t("native.settings.chat.messagesFromSamePersonWithin")))
                    .child(self.check("chat.preview", t("native.settings.chat.previewLinksAndMedia"), cx))
                    .child(Hint::new(t("native.settings.chat.showImagesVideosAndLink")))
                    .child(preview),
            )
            .child(
                Card::new()
                    .child(CardTitle::new(t("settings.chat.privacyHeading")))
                    .child(self.check("chat.typing", t("settings.chat.sendTypingIndicators"), cx))
                    .child(Hint::new(t("native.settings.chat.letOthersSeeWhenYoure"))),
            )
    }
}
