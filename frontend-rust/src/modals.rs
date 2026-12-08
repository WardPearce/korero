//! `Modal.svelte` and the dialogs built on it: connect, sign in, create/join/delete channel,
//! AFK message and safety-code verification.

use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, IntoElement, MouseButton};

use crate::app::{KoreroApp, Modal, TextField};
use crate::state::ConnectStep;
use crate::theme::{self, *};
use crate::ui::{self, Size, Variant};

/// `.dialog-actions`: right-aligned buttons.
fn actions() -> Div {
    div().flex().flex_wrap().justify_end().gap(px(8.))
}

impl KoreroApp {
    pub fn render_modal(&self, modal: Modal, cx: &mut Context<Self>) -> impl IntoElement {
        let (icon, title, description, body): (Option<&str>, String, Option<String>, AnyElement) = match modal {
            Modal::Connect => self.connect_dialog(cx),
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
                            .child(ui::button("create-account", Variant::Outline, Size::Default).child("Create account").on_click(cx.listener(hosted_unavailable)))
                            .child(ui::button("sign-in", Variant::Default, Size::Default).child("Sign in").on_click(cx.listener(hosted_unavailable))),
                    )
                    .when_some(self.live.as_ref().and_then(|live| live.identity_error.clone()), |this, error| this.child(ui::form_error(error)))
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
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.live.is_none() {
                                            return this.close_modal(cx);
                                        }
                                        this.live.as_mut().unwrap().identity_error = None;
                                        this.active_field = Some(TextField::DisplayName);
                                        this.open_modal(Modal::LocalIdentity, cx);
                                    })),
                            )
                            .child(ui::hint_text("Your private key stays on this device only.").text_center())
                            .child(ui::button("link-device", Variant::Outline, Size::Default).w_full().child("Link this device").on_click(cx.listener(hosted_unavailable))),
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
                    .child(ui::field("Channel password", self.form_input(TextField::ChannelPassword, "join-password", "", cx)))
                    .when_some(self.live.as_ref().and_then(|live| live.notice.clone()), |this, notice| this.child(ui::form_error(notice)))
                    .child(
                        ui::button("join-submit", Variant::Default, Size::Default)
                            .w_full()
                            .child("Join voice")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let password = this.field_text(TextField::ChannelPassword);
                                this.join_voice(id, Some(password), cx);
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
                    .child(ui::field("Message", self.form_input(TextField::AfkMessage, "afk-message", "Optional", cx)))
                    .child(
                        ui::button("afk-submit", Variant::Default, Size::Default)
                            .w_full()
                            .child(if self.afk { "Save message" } else { "Go AFK" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_afk_message(cx);
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            ),
            Modal::LocalIdentity => self.local_identity_dialog(cx),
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
            .when(self.modal_dismissible(modal), |this| {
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
                    if this.modal.is_some_and(|modal| this.modal_dismissible(modal)) {
                        this.close_modal(cx);
                    }
                }),
            )
            .child(dialog)
    }
}

fn hosted_unavailable(this: &mut KoreroApp, _: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut Context<KoreroApp>) {
    if let Some(live) = this.live.as_mut() {
        live.identity_error = Some("Hosted accounts aren’t available in the native client yet. Continue with a local identity.".into());
        cx.notify();
    }
}

type DialogParts = (Option<&'static str>, String, Option<String>, AnyElement);

impl KoreroApp {
    /// Sign-in dialogs can't be dismissed until there is an identity to connect with.
    fn modal_dismissible(&self, modal: Modal) -> bool {
        let needs_identity = self.live.as_ref().is_some_and(|live| live.identity.is_none());
        match modal {
            Modal::SignIn => false,
            Modal::LocalIdentity => !needs_identity,
            Modal::Connect => !self.live.as_ref().is_some_and(|live| live.connect.busy),
            _ => true,
        }
    }

    /// `ConnectServerModal.svelte`: address, certificate approval, then access details.
    fn connect_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let Some(live) = self.live.as_ref() else {
            // Demo mode keeps the static form.
            return (
                Some("cable"),
                "Connect to a server".into(),
                Some("Paste an invitation link or enter a server address.".into()),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(ui::field("Server address or invitation link", ui::input("", "example.com:8443")))
                    .child(self.check("connect.remember", "Save this server address", cx))
                    .child(ui::button("connect-submit", Variant::Default, Size::Default).w_full().child("Connect").child(ui::icon("arrow-right", 16., primary_foreground())))
                    .into_any_element(),
            );
        };
        let connect = &live.connect;
        let busy = connect.busy;
        let error = connect.error.clone();
        let submit_label = if busy { "Connecting…" } else { "Connect" };
        let form = || div().flex().flex_col().gap(px(12.)).when_some(error.clone(), |this, error| this.child(ui::form_error(error)));
        match &connect.step {
            ConnectStep::Trust { contact, previous } => {
                let title = if previous.is_some() { "Server certificate changed" } else { "Trust this server?" };
                let fingerprint = |label: &'static str, value: String| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(div().text_size(text_small()).text_color(muted_foreground()).child(label))
                        .child(ui::key_display(value))
                };
                (
                    Some("shield-alert"),
                    title.into(),
                    Some(contact.origin.to_string()),
                    form()
                        .child(div().child("Compare the certificate fingerprint with the one provided by your server operator."))
                        .when_some(*previous, |this, previous| this.child(fingerprint("Previously trusted SHA-256", previous.display())))
                        .child(fingerprint("Presented SHA-256", contact.fingerprint.display()))
                        .child(
                            actions()
                                .child(ui::button("trust-back", Variant::Outline, Size::Default).child("Back").on_click(cx.listener(|this, _, _, cx| this.connect_back(cx))))
                                .child(
                                    ui::button("trust-approve", Variant::Default, Size::Default)
                                        .child("Trust and continue")
                                        .on_click(cx.listener(|this, _, _, cx| this.connect_approve_trust(cx))),
                                ),
                        )
                        .into_any_element(),
                )
            }
            ConnectStep::Access => {
                let Some(discovery) = connect.discovery.as_ref() else { return self.connect_address_parts(cx) };
                let info = &discovery.info;
                let token_field = info.setup_required || info.owner_recovery;
                let claiming = token_field && !self.field_text(TextField::SetupToken).trim().is_empty();
                let password_field = info.password_required;
                let invitation_field = connect.invitation_required && !claiming;
                (
                    Some(if info.password_required { "lock-keyhole" } else { "cable" }),
                    info.name.clone(),
                    Some(discovery.http.origin().to_string()),
                    form()
                        .when(token_field, |this| {
                            this.child(ui::field("Server setup token", self.form_input(TextField::SetupToken, "setup-token", "", cx)))
                                .child(ui::hint_text("Enter the token to claim ownership, or leave it blank to connect as a member."))
                        })
                        .when(password_field, |this| this.child(ui::field("Server password", self.form_input(TextField::ServerPassword, "server-password", "", cx))))
                        .when(invitation_field, |this| this.child(ui::field("Invitation code", self.form_input(TextField::InvitationCode, "invitation-code", "", cx))))
                        .child(
                            actions()
                                .child(ui::button("access-back", Variant::Outline, Size::Default).child("Back").on_click(cx.listener(|this, _, _, cx| this.connect_back(cx))))
                                .child(
                                    ui::button("access-submit", Variant::Default, Size::Default)
                                        .child(if busy { "Connecting…" } else if claiming { "Set up server" } else { "Connect" })
                                        .child(ui::icon("arrow-right", 16., primary_foreground()))
                                        .on_click(cx.listener(|this, _, _, cx| this.connect_sign_in(cx))),
                                ),
                        )
                        .into_any_element(),
                )
            }
            ConnectStep::Address => {
                let _ = submit_label;
                self.connect_address_parts(cx)
            }
        }
    }

    fn connect_address_parts(&self, cx: &mut Context<Self>) -> DialogParts {
        let live = self.live.as_ref().expect("live mode");
        let busy = live.connect.busy;
        let remember = live.connect.remember;
        (
            Some("cable"),
            "Connect to a server".into(),
            Some("Paste an invitation link or enter a server address.".into()),
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .when_some(live.connect.error.clone(), |this, error| this.child(ui::form_error(error)))
                .child(ui::field("Server address or invitation link", self.form_input(TextField::ServerAddress, "server-address", "example.com:8443", cx)))
                .child(ui::checkbox("connect-remember", "Save this server address", remember).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(live) = this.live.as_mut() {
                        live.connect.remember = !live.connect.remember;
                    }
                    cx.notify();
                })))
                .child(
                    ui::button("connect-submit", Variant::Default, Size::Default)
                        .w_full()
                        .child(if busy { "Connecting…" } else { "Connect" })
                        .child(ui::icon("arrow-right", 16., primary_foreground()))
                        .on_click(cx.listener(|this, _, _, cx| this.connect_submit_address(cx))),
                )
                .into_any_element(),
        )
    }

    /// Creating a local identity, or restoring one from an encrypted backup.
    fn local_identity_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let live = self.live.as_ref();
        let busy = live.is_some_and(|live| live.identity_busy);
        let error = live.and_then(|live| live.identity_error.clone());
        (
            Some("key-round"),
            "Set up a local identity".into(),
            Some("Your private key stays on this device. Servers see the display name you choose.".into()),
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .when_some(error, |this, error| this.child(ui::form_error(error)))
                .when(live.is_some_and(|live| live.store.secret_backend() == crate::state::store::SecretBackend::File), |this| {
                    this.child(ui::hint_text("No system credential store is available, so keys are kept in a file only your user account can read."))
                })
                .child(ui::field("Display name", self.form_input(TextField::DisplayName, "display-name", "", cx)))
                .child(
                    ui::button("identity-create", Variant::Default, Size::Default)
                        .w_full()
                        .child("Create identity")
                        .on_click(cx.listener(|this, _, _, cx| this.create_local_identity(cx))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .mt(px(4.))
                        .pt(px(16.))
                        .border_t_1()
                        .border_color(border())
                        .child(div().font_weight(FontWeight::SEMIBOLD).child("Restore an identity backup"))
                        .child(ui::hint_text("Use an export from Identity settings in any Korero.chat app to keep your existing accounts."))
                        .child(ui::field("Identity backup", self.form_input(TextField::IdentityBackup, "identity-backup", "Paste the exported text", cx)))
                        .child(ui::field("Passphrase", self.form_input(TextField::IdentityPassphrase, "identity-passphrase", "", cx)))
                        .child(
                            ui::button("identity-import", Variant::Outline, Size::Default)
                                .w_full()
                                .child(if busy { "Restoring…" } else { "Restore identity" })
                                .on_click(cx.listener(|this, _, _, cx| this.import_local_identity(cx))),
                        ),
                )
                .child(
                    ui::button("identity-back", Variant::Link, Size::Default)
                        .child("Back")
                        .on_click(cx.listener(|this, _, _, cx| this.open_modal(Modal::SignIn, cx))),
                )
                .into_any_element(),
        )
    }
}
