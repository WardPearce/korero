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
    pub fn render_modal(&mut self, modal: Modal, cx: &mut Context<Self>) -> impl IntoElement {
        let (icon, title, description, body): (Option<&str>, String, Option<String>, AnyElement) = match modal {
            Modal::Connect => self.connect_dialog(cx),
            Modal::SignIn => self.sign_in_dialog(cx),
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
            Modal::RevokeSession => self.revoke_session_dialog(cx),
            Modal::MemberVolume => self.member_volume_dialog(cx),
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

        let backdrop = div()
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
            .child(dialog);
        self.track_slider_drag(backdrop, cx)
    }
}

type DialogParts = (Option<&'static str>, String, Option<String>, AnyElement);

impl KoreroApp {
    /// Sign-in dialogs can't be dismissed until there is an identity to connect with.
    fn modal_dismissible(&self, modal: Modal) -> bool {
        match modal {
            // `dismissible={false}` in AccountSetup and LocalIdentitySetup.
            Modal::SignIn | Modal::LocalIdentity => false,
            Modal::Connect => !self.live.as_ref().is_some_and(|live| live.connect.busy),
            Modal::RevokeSession => !self.live.as_ref().is_some_and(|live| live.account.revoking),
            _ => true,
        }
    }

    /// `MemberMenu`'s volume slider, as a dialog: how loud someone plays on this device.
    fn member_volume_dialog(&mut self, cx: &mut Context<Self>) -> DialogParts {
        let name = self.audio_ui.member_volume.as_ref().map(|(_, name)| name.clone()).unwrap_or_default();
        (
            Some("volume-2"),
            format!("Volume for {name}"),
            Some("Only changes how loud they play on this device.".into()),
            div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(self.slider_control(crate::app::SliderKind::MemberVolume, "Volume", cx))
                .child(
                    actions()
                        .child(ui::button("volume-reset", Variant::Outline, Size::Default).child("Reset to 100%").on_click(cx.listener(|this, _, _, cx| {
                            if let Some((account, _)) = this.audio_ui.member_volume.clone() {
                                this.set_member_volume(&account, 100, true, cx);
                            }
                        })))
                        .child(ui::button("volume-done", Variant::Default, Size::Default).child("Done").on_click(cx.listener(|this, _, _, cx| this.close_modal(cx)))),
                )
                .into_any_element(),
        )
    }

    /// `ServerSessions.svelte`'s confirmation before revoking a session.
    fn revoke_session_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let page = self.live.as_ref().map(|live| &live.account);
        let target = page.and_then(|page| page.revoke.as_ref());
        let server = self.server_name();
        let description = match target {
            Some(session) if session.current => format!("You’ll be disconnected from {server} on this device."),
            Some(session) => format!(
                "The {} session that signed in {} will be disconnected from {server}.",
                session.device_name,
                crate::state::account::format_time(session.created_at)
            ),
            None => String::new(),
        };
        let revoking = page.is_some_and(|page| page.revoking);
        (
            None,
            "Revoke session?".into(),
            Some(description),
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .when_some(page.and_then(|page| page.revoke_error.clone()), |this, error| this.child(ui::form_error(error)))
                .child(
                    actions()
                        .child(
                            ui::button("revoke-cancel", Variant::Outline, Size::Default)
                                .when(revoking, |this| this.opacity(0.5))
                                .child("Cancel")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !revoking {
                                        this.choose_revoke(None, cx);
                                    }
                                })),
                        )
                        .child(
                            ui::button("revoke-confirm", Variant::Destructive, Size::Default)
                                .when(revoking, |this| this.opacity(0.5))
                                .child(if revoking { "Revoking…" } else { "Revoke" })
                                .on_click(cx.listener(|this, _, _, cx| this.revoke_session(cx))),
                        ),
                )
                .into_any_element(),
        )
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

    /// `AccountSetup.svelte` in sign-in mode.
    fn sign_in_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let live = self.live.is_some();
        let error = self.live.as_ref().and_then(|live| live.identity_error.clone());
        (
            Some("fingerprint"),
            "Sign in to Korero.chat".into(),
            Some("Sign in on any device to restore your encrypted identity, server bookmarks, saved server passwords and themes.".into()),
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .when_some(error, |this, error| this.child(ui::form_error(error)))
                .child(ui::field("Account provider", self.form_input(TextField::AccountProvider, "account-provider", "account.korero.chat", cx)))
                .child(ui::field("Username", self.form_input(TextField::AccountUsername, "account-username", "", cx)))
                .child(ui::field("Password", self.form_password(TextField::AccountPassword, "account-password", cx)))
                .child(
                    div().flex().child(
                        ui::button("forgot", Variant::Link, Size::Default)
                            .px_0()
                            .child("Forgot password?")
                            .on_click(cx.listener(|this, _, _, cx| this.hosted_unavailable(cx))),
                    ),
                )
                .child(
                    actions()
                        .child(
                            ui::button("create-account", Variant::Outline, Size::Default)
                                .child("Create account")
                                .on_click(cx.listener(|this, _, _, cx| this.hosted_unavailable(cx))),
                        )
                        .child(
                            ui::button("sign-in", Variant::Default, Size::Default)
                                .child("Sign in")
                                .on_click(cx.listener(|this, _, _, cx| this.hosted_unavailable(cx))),
                        ),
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
                                .child("Continue without an account")
                                .on_click(cx.listener(|this, _, _, cx| this.continue_without_account(cx))),
                        )
                        .child(ui::hint_text("Your private key is stored on this device.").text_center())
                        .child(ui::button("link-device", Variant::Outline, Size::Default).w_full().child("Link from another device").on_click(cx.listener(
                            move |this, _, _, cx| {
                                if live {
                                    this.device_link_unavailable(cx);
                                }
                            },
                        ))),
                )
                .into_any_element(),
        )
    }

    /// `LocalIdentitySetup.svelte`.
    fn local_identity_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let live = self.live.as_ref();
        let busy = live.is_some_and(|live| live.identity_busy);
        let error = live.and_then(|live| live.identity_error.clone());
        let importing = self.checks.contains("identity.useBackup");
        let backup = live.and_then(|live| live.backup_name.clone());
        (
            Some("fingerprint"),
            "Set up a local identity".into(),
            Some("This device stores your private key. Export an encrypted backup from Identity settings to use your identity on another device.".into()),
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .when_some(error, |this, error| this.child(ui::form_error(error)))
                .child(ui::field("Username", self.form_input(TextField::DisplayName, "local-username", "", cx)))
                .child(self.check("identity.useBackup", "Use an identity backup", cx))
                .when(importing, |this| {
                    this.child(ui::field(
                        "Identity backup",
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                ui::button("identity-backup", Variant::Outline, Size::Small)
                                    .child("Choose file…")
                                    .on_click(cx.listener(|this, _, _, cx| this.choose_identity_backup(cx))),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(text_small())
                                    .text_color(muted_foreground())
                                    .child(backup.unwrap_or_else(|| "No file chosen".into())),
                            ),
                    ))
                    .child(ui::field("Backup passphrase", self.form_input(TextField::IdentityPassphrase, "identity-passphrase", "", cx)))
                })
                .child(
                    actions()
                        .child(
                            ui::button("identity-back", Variant::Outline, Size::Default)
                                .child("Back")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(live) = this.live.as_mut() {
                                        live.identity_error = None;
                                    }
                                    this.open_modal(Modal::SignIn, cx);
                                })),
                        )
                        .child(
                            ui::button("identity-continue", Variant::Default, Size::Default)
                                .child(if busy { "Saving…" } else { "Continue" })
                                .on_click(cx.listener(|this, _, _, cx| this.submit_local_identity(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}
