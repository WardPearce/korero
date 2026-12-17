//! The Account page: the identity on this device (formerly the Identity page) and the focused
//! server's profile, picture and sessions.

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, IntoElement, SharedString};

use crate::app::{KoreroApp, Modal, TextField};
use crate::components::{Avatar, Badge, Button, Card, Field, FormError, FormStatus, Heading, HeadingIcon, Hint, KeyDisplay, Notice, Page, SettingsRow};
use crate::state::account::format_time;
use crate::state::identity::MIN_PASSPHRASE;
use crate::theme::*;

const HOSTED_ONLY: &str = "Hosted accounts aren’t available in the native client yet. Your identity is stored on this device.";

impl KoreroApp {
    pub(super) fn account_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.live.is_none() {
            return self.demo_account_page(cx).into_any_element();
        }
        self.sync_account_page(cx);
        Page::new("user-round", "Account")
            .id("account-content")
            .children(self.identity_cards(cx))
            .children(self.server_cards(cx))
            .into_any_element()
    }

    /// Identity, Link a phone, Encrypted backup, Account provider and Recovery code.
    fn identity_cards(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let live = self.live.as_ref().unwrap();
        let name = if live.profile.username.is_empty() { "Local identity".to_owned() } else { live.profile.username.clone() };
        let public_key = live.identity.as_ref().map(|identity| identity.public_key());
        let ui = &self.identity_ui;
        let passphrase = self.field_text(TextField::ExportPassphrase);
        let can_export = public_key.is_some() && !ui.exporting && passphrase.chars().count() >= MIN_PASSPHRASE;

        let identity = Card::new()
            .child(SettingsRow::new(
                Heading::new(name).hint("Stored on this device"),
                Button::new("sign-out").icon("log-out").label("Sign out").on_click(cx.listener(|this, _, _, cx| this.open_modal(Modal::SignOut, cx))),
            ))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Ed25519 public key"))
            .child(KeyDisplay::new(public_key.unwrap_or_else(|| "No identity on this device.".into())))
            .when_some(ui.notice.clone(), |this, notice| this.child(Notice::new(notice).icon("circle-alert")));

        let link = Card::new()
            .child(Heading::new("Link a phone").hint("Sign in on another device without your password. Scan a QR code, then enter the link code shown with it."))
            .child(div().flex().child(Button::new("link-phone").primary().icon("smartphone").label("Show link code").on_click(cx.listener(|this, _, _, cx| {
                this.hosted_account_notice("Linking another device isn’t available in the native client yet. Export an encrypted backup instead.", cx)
            }))));

        let backup = Card::new()
            .child(Heading::new("Encrypted backup").hint("Download your private key, encrypted with a passphrase of at least 12 characters."))
            .child(Field::new("Passphrase", self.form_password(TextField::ExportPassphrase, "export-passphrase", cx)))
            .child(div().flex().child(
                Button::new("export")
                    .label(if ui.exporting { "Exporting…" } else { "Export identity" })
                    .disabled(!can_export)
                    .on_click(cx.listener(|this, _, _, cx| this.export_identity(cx))),
            ))
            .when_some(ui.export_status.clone(), |this, status| this.child(FormStatus::new(status)))
            .when_some(ui.export_error.clone(), |this, error| this.child(FormError::new(error)));

        let provider = Card::new()
            .child(Heading::new("Account provider").hint("Move your identity and saved servers to a different provider."))
            .child(div().flex().child(
                Button::new("transfer").label("Transfer to another provider").on_click(cx.listener(|this, _, _, cx| this.hosted_account_notice(HOSTED_ONLY, cx))),
            ));

        let recovery = Card::new().child(SettingsRow::new(
            Heading::new("Recovery code").hint("Save a recovery code so you can reset your account password."),
            Button::new("recovery").label("Create recovery code").on_click(cx.listener(|this, _, _, cx| this.hosted_account_notice(HOSTED_ONLY, cx))),
        ));

        vec![identity.into_any_element(), link.into_any_element(), backup.into_any_element(), provider.into_any_element(), recovery.into_any_element()]
    }

    /// Server profile, Profile picture and Server sessions, for the focused server.
    fn server_cards(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(snapshot) = self.focused_snapshot() else {
            return vec![Notice::new("Connect to a voice server to manage your profile, picture and sessions there.").into_any_element()];
        };
        let display_name = snapshot.account.display_name.clone();
        let page = &self.live.as_ref().unwrap().account;
        let server = self.server_name();
        let draft = self.field_text(TextField::ProfileName);
        let can_save = !page.saving && !draft.trim().is_empty() && draft.trim() != display_name;

        let profile = Card::new()
            .child(SettingsRow::new(
                Heading::new("Server profile").hint(server.clone()),
                Button::new("disconnect").icon("arrow-down-left").label("Disconnect").on_click(cx.listener(|this, _, _, cx| {
                    let index = this.focused_server;
                    this.disconnect_server(index, cx);
                })),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(space::MD)
                    .child(div().flex_1().min_w(px(240.)).child(Field::new("Display name", self.form_input(TextField::ProfileName, "profile-name", "", cx))))
                    .child(
                        Button::new("save-name")
                            .primary()
                            .label(if page.saving { "Saving…" } else { "Save name" })
                            .disabled(!can_save)
                            .on_click(cx.listener(|this, _, _, cx| this.save_display_name(cx))),
                    ),
            )
            .when_some(page.status.clone(), |this, status| this.child(FormStatus::new(status)))
            .when_some(page.error.clone(), |this, error| this.child(FormError::new(error)));

        let has_picture = page.picture.is_some();
        let picture = Card::new()
            .child(Heading::new("Profile picture").hint("PNG, JPEG, or WebP up to 10 MiB. It’s cropped to a centred square."))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(space::LG)
                    .child(Avatar::new(display_name.clone()).size(64.).image(page.picture.clone()))
                    .child(
                        Button::new("replace-picture")
                            .icon("upload")
                            .label(if page.picture_busy { "Uploading…" } else { "Replace" })
                            .disabled(page.picture_busy)
                            .on_click(cx.listener(|this, _, _, cx| this.replace_picture(cx))),
                    )
                    .child(
                        Button::new("remove-picture")
                            .ghost()
                            .icon("trash-2")
                            .label("Remove")
                            .disabled(page.picture_busy || !has_picture)
                            .on_click(cx.listener(|this, _, _, cx| this.upload_picture(None, cx))),
                    ),
            )
            .when_some(page.picture_status.clone(), |this, status| this.child(FormStatus::new(status)))
            .when_some(page.picture_error.clone(), |this, error| this.child(FormError::new(error)));

        let busy = page.loading || page.revoke.is_some();
        let mut sessions = Card::new().child(SettingsRow::new(
            Heading::new("Server sessions").hint(server),
            Button::new("sessions-refresh").label("Refresh").disabled(busy).on_click(cx.listener(|this, _, _, cx| this.load_sessions(cx))),
        ));
        if page.loading {
            sessions = sessions.child(Hint::new("Loading sessions…"));
        } else if let Some(error) = page.load_error.clone() {
            sessions = sessions.child(FormError::new(error));
        } else if page.sessions.is_empty() {
            sessions = sessions.child(Hint::new("No active sessions."));
        } else {
            sessions = sessions.children(page.sessions.iter().enumerate().map(|(index, session)| {
                let target = session.clone();
                session_row(
                    index,
                    session.device_name.clone().into(),
                    session.current,
                    vec![format!("Last active {}", format_time(session.last_active)), format!("Signed in {}", format_time(session.created_at))],
                )
                .child(Button::new(("revoke", index)).label("Revoke").on_click(cx.listener(move |this, _, _, cx| this.choose_revoke(Some(target.clone()), cx))))
            }));
        }
        if page.revoked {
            sessions = sessions.child(FormStatus::new("Session revoked."));
        }
        vec![profile.into_any_element(), picture.into_any_element(), sessions.into_any_element()]
    }

    /// The sample page shown in demo mode.
    fn demo_account_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let sessions = [
            ("Korero.chat desktop · Linux", "Signed in 2 Dec · Current session", true),
            ("Firefox · Windows", "Signed in 18 Nov · Last active yesterday", false),
            ("Korero.chat · Android", "Signed in 3 Oct · Last active 4 Dec", false),
        ];
        Page::new("user-round", "Account")
            .id("account-content")
            .child(
                Card::new()
                    .child(SettingsRow::new(Heading::new("ward").hint("Hosted by id.korero.chat"), Button::new("sign-out").icon("log-out").label("Sign out")))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Ed25519 public key"))
                    .child(KeyDisplay::new("MCowBQYDK2VwAyEAq4n9Ls0xF6tW2pB7cR1yD8eH3uJ5kM9vN2zQ4aX0sYc=")),
            )
            .child(
                Card::new()
                    .child(Heading::new("Link a phone").hint("Sign in on another device without your password. Scan a QR code, then enter the link code shown with it."))
                    .child(div().flex().child(Button::new("link-phone").primary().icon("smartphone").label("Show link code"))),
            )
            .child(
                Card::new()
                    .child(Heading::new("Encrypted backup").hint("Download your private key, encrypted with a passphrase of at least 12 characters."))
                    .child(Field::new("Passphrase", self.form_password(TextField::ExportPassphrase, "export-passphrase", cx)))
                    .child(div().flex().child(Button::new("export").label("Export identity").disabled(true))),
            )
            .child(
                Card::new()
                    .child(Heading::new("Account provider").hint("Move your identity and saved servers to a different provider."))
                    .child(div().flex().child(Button::new("transfer").label("Transfer to another provider"))),
            )
            .child(Card::new().child(SettingsRow::new(
                Heading::new("Recovery code").hint("Save a recovery code so you can reset your account password."),
                Button::new("recovery").label("Create recovery code"),
            )))
            .child(
                Card::new()
                    .child(SettingsRow::new(Heading::new("Server profile").hint(self.server_name()), Button::new("disconnect").icon("arrow-down-left").label("Disconnect")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_end()
                            .gap(space::MD)
                            .child(div().flex_1().min_w(px(240.)).child(Field::new("Display name", self.form_input(TextField::ProfileName, "profile-name", "Ward", cx))))
                            .child(Button::new("save-name").primary().label("Save name")),
                    ),
            )
            .child(
                Card::new()
                    .child(Heading::new("Profile picture").hint("PNG, JPEG, or WebP up to 10 MiB. It’s cropped to a centred square."))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::LG)
                            .child(Avatar::new("Ward").size(64.))
                            .child(Button::new("replace-picture").icon("upload").label("Replace"))
                            .child(Button::new("remove-picture").ghost().icon("trash-2").label("Remove")),
                    ),
            )
            .child(
                Card::new().child(SettingsRow::new(Heading::new("Server sessions").hint(self.server_name()), Button::new("sessions-refresh").label("Refresh"))).children(
                    sessions.iter().enumerate().map(|(index, (device, detail, current))| {
                        session_row(index, (*device).into(), *current, vec![(*detail).to_owned()])
                            .child(Button::new(("revoke", index)).small().label("Revoke"))
                    }),
                ),
            )
    }
}

/// One row of the sessions list: an icon, the device, and detail lines. The caller adds the
/// revoke button.
fn session_row(index: usize, device: SharedString, current: bool, details: Vec<String>) -> gpui::Stateful<gpui::Div> {
    let phone = device.contains("Android") || device.contains("iOS");
    div()
        .id(("session", index))
        .flex()
        .items_center()
        .justify_between()
        .gap(space::MD)
        .pt(space::LG)
        .border_t_1()
        .border_color(border())
        .child(
            div()
                .flex()
                .items_center()
                .gap(space::CONTROL_X)
                .flex_1()
                .min_w_0()
                .child(HeadingIcon::new(if phone { "smartphone" } else { "server" }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::XXS)
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(space::SM)
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(device))
                                .when(current, |this| this.child(Badge::new("Current session").role(true))),
                        )
                        .children(details.into_iter().map(Hint::new)),
                ),
        )
}
