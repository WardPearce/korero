//! `routes/settings/screen-sharing/+page.svelte`: the codec and your own preview.

use gpui::{div, prelude::*, Context, IntoElement};

use crate::app::KoreroApp;
use crate::components::{Card, Checkbox, Heading, Hint, Page};

impl KoreroApp {
    pub(super) fn screen_sharing_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let hide = self.prefs.hide_preview_in_background;
        Page::new("monitor-up", "Screen sharing")
            .id("screen-sharing-content")
            .child(
                Card::new()
                    .child(Heading::new("Video").hint("Applies to screen and camera shares you start from now on."))
                    .child(
                        div()
                            .child(self.pref_select("screen-codec", "Video codec", |p| p.screen_codec, |p, v| p.screen_codec = v, cx))
                            .child(Hint::new(
                                "H.264 can be encoded by your graphics card, so it keeps up while you play games. Some Linux browsers can’t play it, so choose VP8 if viewers report they can’t watch. Korero uses the other codec when your server can’t send the one you chose.",
                            )),
                    ),
            )
            .child(
                Card::new().child(Heading::new("Your preview")).child(
                    div()
                        .child(Checkbox::new("hide-preview", "Hide my stream while Korero isn’t in focus", hide).on_toggle(cx.listener(
                            |this, checked: &bool, _, cx| {
                                let checked = *checked;
                                this.update_prefs(|prefs| prefs.hide_preview_in_background = checked, cx)
                            },
                        )))
                        .child(Hint::new("Your share keeps streaming. Hiding your own preview saves resources while you’re in another app, such as a game.")),
                ),
            )
    }
}
