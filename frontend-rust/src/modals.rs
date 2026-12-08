//! `Modal.svelte` and the dialogs built on it: connect, sign in, create/join/delete channel,
//! AFK message and safety-code verification.

use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, IntoElement, MouseButton};

use crate::app::{KoreroApp, Modal};
use crate::theme::{self, *};
use crate::ui::{self, Size, Variant};

/// `.dialog-actions`: right-aligned buttons.
fn actions() -> Div {
    div().flex().flex_wrap().justify_end().gap(px(8.))
}

impl KoreroApp {
    pub fn render_modal(&self, modal: Modal, cx: &mut Context<Self>) -> impl IntoElement {
        let (icon, title, description, body): (Option<&str>, String, Option<String>, AnyElement) = match modal {
            Modal::Connect => (
                Some("cable"),
                "Connect to a server".into(),
                Some("Paste an invitation link or enter a server address.".into()),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(ui::field("Server address or invitation link", ui::input("", "example.com:8443")))
                    .child(self.check("connect.remember", "Save this server address", cx))
                    .child(
                        ui::button("connect-submit", Variant::Default, Size::Default)
                            .w_full()
                            .child("Connect")
                            .child(ui::icon("arrow-right", 16., primary_foreground())),
                    )
                    .into_any_element(),
            ),
            Modal::SignIn => (
                Some("fingerprint"),
                "Sign in to Korero.chat".into(),
                Some("Your account keeps your identity and saved servers in sync across devices.".into()),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(ui::field("Account provider", ui::input("", "https://id.korero.chat")))
                    .child(ui::field("Username", ui::input("", "")))
                    .child(ui::field("Password", ui::password_input(0)))
                    .child(div().flex().child(ui::button("forgot", Variant::Link, Size::Default).child("Forgot password?")))
                    .child(
                        actions()
                            .child(ui::button("create-account", Variant::Outline, Size::Default).child("Create account"))
                            .child(ui::button("sign-in", Variant::Default, Size::Default).child("Sign in")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .mt(px(4.))
                            .pt(px(16.))
                            .border_t_1()
                            .border_color(border())
                            .child(
                                ui::button("continue-local", Variant::Outline, Size::Default)
                                    .w_full()
                                    .child("Continue with a local identity")
                                    .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                            )
                            .child(ui::hint_text("Your private key stays on this device only.").text_center())
                            .child(ui::button("link-device", Variant::Outline, Size::Default).w_full().child("Link this device")),
                    )
                    .into_any_element(),
            ),
            Modal::CreateChannel => (
                None,
                "Create a channel".into(),
                Some("Add a voice channel to this server.".into()),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(ui::field("Channel name", ui::input("", "")))
                    .child(ui::field("Description", ui::textarea("", "Optional", 2)))
                    .child(ui::select_field("new-parent", "Parent channel", "Top level"))
                    .child(ui::field("Channel password", ui::input("", "Optional")))
                    .child(ui::button("create-channel", Variant::Default, Size::Default).w_full().child("Create channel"))
                    .into_any_element(),
            ),
            Modal::JoinPassword(id) => (
                Some("lock-keyhole"),
                format!("Join {}", self.channel(id).name),
                Some("Enter the password for this channel.".into()),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(ui::field("Channel password", ui::input("", "")))
                    .child(
                        ui::button("join-submit", Variant::Default, Size::Default)
                            .w_full()
                            .child("Join voice")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.voice_channel = Some(id);
                                this.close_modal(cx);
                            })),
                    )
                    .into_any_element(),
            ),
            Modal::DeleteChannel(id) => (
                None,
                "Delete channel?".into(),
                Some(format!("This permanently deletes {} and its messages.", self.channel(id).name)),
                actions()
                    .child(ui::button("delete-cancel", Variant::Outline, Size::Default).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                    .child(ui::button("delete-confirm", Variant::Destructive, Size::Default).child("Delete channel"))
                    .into_any_element(),
            ),
            Modal::DeleteTheme => (
                None,
                "Delete custom theme?".into(),
                Some(format!(
                    "This removes the theme from this device. If it is active, the app switches to {}.",
                    theme::default_theme().name
                )),
                actions()
                    .child(ui::button("theme-delete-cancel", Variant::Outline, Size::Default).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                    .child(
                        ui::button("theme-delete-confirm", Variant::Destructive, Size::Default)
                            .child("Delete theme")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.delete_edited_theme(cx);
                                this.close_modal(cx);
                            })),
                    )
                    .into_any_element(),
            ),
            Modal::AfkMessage => (
                None,
                "AFK message".into(),
                Some("People who can see your voice channel can read this message while you’re AFK.".into()),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(ui::field("Message", ui::input("", "Optional")))
                    .child(
                        ui::button("afk-submit", Variant::Default, Size::Default)
                            .w_full()
                            .child(if self.afk { "Save message" } else { "Go AFK" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.afk = true;
                                this.close_modal(cx);
                            })),
                    )
                    .into_any_element(),
            ),
            Modal::SafetyCode => (
                Some("shield-check"),
                "Compare safety codes".into(),
                Some("Ask Aroha Ngata to open this conversation and share their safety code in person or through a trusted channel.".into()),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(div().text_size(text_small()).text_color(muted_foreground()).child("Your safety code"))
                            .child(ui::key_display("4821 0937 5512 8840 1265").text_size(px(18.)).text_center()),
                    )
                    .child(ui::field("Safety code from your contact", ui::input("", "0000 0000 0000 0000 0000")))
                    .child(
                        actions()
                            .child(ui::button("safety-cancel", Variant::Outline, Size::Default).child("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                            .child(ui::button("safety-verify", Variant::Default, Size::Default).child("Verify safety code")),
                    )
                    .into_any_element(),
            ),
        };

        let heading = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .when_some(icon, |this, name| this.child(ui::heading_icon(name)))
            .child(div().flex_1().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(title))
            .when(modal != Modal::SignIn, |this| {
                this.child(ui::icon_button("dialog-close", "x").on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
            });

        let dialog = div()
            .id("dialog")
            .flex()
            .flex_col()
            .w(px(512.))
            .max_h(gpui::relative(0.9))
            .overflow_y_scroll()
            .p(px(16.))
            .rounded(radius_xl())
            .border_1()
            .border_color(border())
            .bg(popover())
            .shadow(shadow_floating())
            // Clicks inside the dialog shouldn't reach the backdrop.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(heading)
            .when_some(description, |this, text| {
                this.child(div().mt(px(8.)).mb(px(16.)).text_color(muted_foreground()).child(text))
            })
            .child(body);

        div()
            .id("backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::black(0.55))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.modal != Some(Modal::SignIn) {
                        this.close_modal(cx);
                    }
                }),
            )
            .child(dialog)
    }
}
