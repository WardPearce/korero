//! `routes/settings/screen-sharing/+page.svelte`: the codec and your own preview.

use crate::i18n::t;
use gpui::{div, prelude::*, Context, IntoElement};

use crate::app::KoreroApp;
use crate::components::{Card, Checkbox, Heading, Hint, Page};

impl KoreroApp {
    pub(super) fn screen_sharing_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let hide = self.prefs.hide_preview_in_background;
        Page::new("monitor-up", t("settings.screenSharing.title"))
            .id("screen-sharing-content")
            .child(
                Card::new()
                    .child(Heading::new(t("settings.screenSharing.videoHeading")).hint(t("native.settings.screenSharing.appliesToNewScreenShares")))
                    .child(
                        div()
                            .child(self.pref_select("screen-codec", t("settings.screenSharing.codec"), |p| p.screen_codec, |p, v| p.screen_codec = v, cx))
                            .child(Hint::new(
                                t("native.settings.screenSharing.automaticPrefersHardwareEncodingWhen"),
                            )),
                    ),
            )
            .child(
                Card::new().child(Heading::new(t("settings.screenSharing.previewHeading"))).child(
                    div()
                        .child(Checkbox::new("hide-preview", t("settings.screenSharing.hidePreview"), hide).on_toggle(cx.listener(
                            |this, checked: &bool, _, cx| {
                                let checked = *checked;
                                this.update_prefs(|prefs| prefs.hide_preview_in_background = checked, cx)
                            },
                        )))
                        .child(Hint::new(t("settings.screenSharing.hidePreviewHint"))),
                ),
            )
    }
}
