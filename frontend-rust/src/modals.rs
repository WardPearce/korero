//! `Modal.svelte` and the dialogs built on it: connect, sign in, create/join/delete channel,
//! AFK message and safety-code verification.

use gpui::{div, prelude::*, px, AnyElement, Context, Div, IntoElement, MouseButton, SharedString};

use crate::app::{KoreroApp, Modal, TextField};
use crate::components::{Button, Dialog, DialogActions, Field, FormError, Hint, KeyDisplay, Select, TextArea, TextInput};
use crate::state::ConnectStep;
use crate::theme::{self, *};

/// `.dialog-actions`: right-aligned buttons.
fn actions() -> Div {
    DialogActions::new()
}

fn column() -> Div {
    div().flex().flex_col().gap(space::LG)
}

/// A labelled detail in the connection info dialog.
fn detail(label: &'static str, value: impl IntoElement) -> Div {
    div().flex().flex_col().gap(space::XS).child(div().text_size(text_small()).text_color(muted_foreground()).child(label)).child(value)
}

impl KoreroApp {
    pub fn render_modal(&mut self, modal: Modal, cx: &mut Context<Self>) -> impl IntoElement {
        let (icon, title, description, body): (Option<&str>, String, Option<String>, AnyElement) = match modal {
            #[cfg(feature = "screen-share")]
            Modal::ScreenShare if self.screen_picker_open() => (
                None,
                "Choose what to share".into(),
                Some("Select an entire screen or a single window.".into()),
                self.screen_source_picker(cx),
            ),
            #[cfg(feature = "screen-share")]
            Modal::ScreenShare => (
                None,
                "Share screen".into(),
                Some("Choose a window or entire display to share with your current voice channel.".into()),
                self.screen_share_setup(cx),
            ),
            Modal::Connect => self.connect_dialog(cx),
            Modal::SignIn => self.sign_in_dialog(cx),
            Modal::CreateChannel if self.live.is_some() => (
                None,
                "Create a channel".into(),
                Some("Add a voice channel to this server.".into()),
                self.live_channel_form(true, cx).into_any_element(),
            ),
            Modal::CreateChannel => (
                None,
                "Create a channel".into(),
                Some("Add a voice channel to this server.".into()),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(Field::new("Channel name", TextInput::new("new-channel-name")))
                    .child(Field::new("Description", TextArea::new("", "Optional", 2)))
                    .child(Field::new("Parent channel", self.parent_select(cx)))
                    .child(Field::new("Channel password", TextInput::new("new-channel-password").placeholder("Optional")))
                    .child(Button::new("create-channel").primary().label("Create channel").w_full())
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
                    .child(Field::new("Channel password", self.form_input(TextField::ChannelPassword, "join-password", "", cx)))
                    .when_some(self.live.as_ref().and_then(|live| live.notice.clone()), |this, notice| this.child(FormError::new(notice)))
                    .child(
                        Button::new("join-submit").primary()
                            .w_full()
                            .label("Join voice")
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
                column()
                    .children(self.channel_delete.feedback())
                    .child(actions()
                        .child(Button::new("delete-cancel").label("Cancel").disabled(self.channel_delete.busy())
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                        .child(Button::new("delete-confirm").destructive().label("Delete channel")
                            .disabled(!self.can_delete_channel(id) || self.channel_delete.busy())
                            .on_click(cx.listener(|this, _, _, cx| this.delete_channel(cx)))))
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
                    .child(Button::new("theme-delete-cancel").label("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                    .child(
                        Button::new("theme-delete-confirm").destructive()
                            .label("Delete theme")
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
                    .child(Field::new("Message", self.form_input(TextField::AfkMessage, "afk-message", "Optional", cx)))
                    .child(
                        Button::new("afk-submit").primary()
                            .w_full()
                            .label(if self.afk { "Save message" } else { "Go AFK" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_afk_message(cx);
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            ),
            Modal::LocalIdentity => self.local_identity_dialog(cx),
            Modal::RevokeSession => self.revoke_session_dialog(cx),
            Modal::CropPicture => (
                None,
                "Crop profile picture".into(),
                Some("Drag the image to position it and use Zoom to adjust the crop.".into()),
                self.picture_crop_dialog(cx),
            ),
            Modal::MemberVolume => self.member_volume_dialog(cx),
            Modal::MemberAction => self.member_action_dialog(cx),
            Modal::Poke => self.poke_dialog(cx),
            Modal::SignOut => self.sign_out_dialog(cx),
            Modal::RemoveServer(index) => self.remove_server_dialog(index, cx),
            Modal::ConnectionInfo(index) => self.connection_info_dialog(index, cx),
            Modal::ChatMedia => self.chat_media_dialog(cx),
            Modal::DeleteMessage | Modal::DeleteDemoMessage { .. } => self.delete_message_dialog(cx),
            Modal::DeleteDirect => (
                None,
                "Delete message?".into(),
                Some("This removes the message from the conversation.".into()),
                actions()
                    .child(Button::new("keep-direct").label("Cancel").on_click(cx.listener(|app, _, _, cx| app.close_modal(cx))))
                    .child(Button::new("delete-direct").label("Delete message").destructive()
                        .on_click(cx.listener(|app, _, _, cx| app.delete_direct(cx))))
                    .into_any_element(),
            ),
            Modal::SafetyCode if self.live.is_some() => self.direct_safety_dialog(cx),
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
                            .child(KeyDisplay::new("4821 0937 5512 8840 1265").text_size(px(18.)).text_center()),
                    )
                    .child(Field::new("Safety code from your contact", TextInput::new("safety-code").placeholder("0000 0000 0000 0000 0000")))
                    .child(
                        actions()
                            .child(Button::new("safety-cancel").label("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                            .child(Button::new("safety-verify").primary().label("Verify safety code")),
                    )
                    .into_any_element(),
            ),
        };

        let dismissible = self.modal_dismissible(modal);
        let close = cx.listener(|this, _: &(), _, cx| this.close_modal(cx));
        let dialog = Dialog::new(title)
            .when(modal == Modal::ChatMedia, |dialog| dialog.width(px(960.)))
            .icon(icon)
            .description(description)
            .when(dismissible, |this| this.on_dismiss(move |window, cx| close(&(), window, cx)))
            .when(modal == Modal::CropPicture, |dialog| dialog
                .on_mouse_move(cx.listener(|this, event, _, cx| this.drag_picture(event, cx)))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.finish_picture_drag())))
            .child(body);
        #[cfg(feature = "screen-share")]
        let dialog = dialog.when(modal == Modal::ScreenShare, |dialog| {
            dialog.width(px(if self.screen_picker_open() { 896. } else { 568. }))
        });
        self.track_slider_drag(dialog, cx)
    }

    fn direct_safety_dialog(&self, cx: &mut Context<Self>) -> (Option<&'static str>, String, Option<String>, AnyElement) {
        let route = self.direct.safety_route.as_ref();
        let name = route.and_then(|route| self.contact(route)).map_or_else(|| "your contact".into(), |contact| contact.name);
        let safety = route.and_then(|route| self.direct_safety(route));
        let status = route.and_then(|route| self.direct_peer_status(route));
        let mut body = column();
        if let Some((code, verified)) = safety {
            let grouped = code.as_bytes().chunks(4).map(|group| std::str::from_utf8(group).unwrap()).collect::<Vec<_>>().join(" ");
            body = body.child(detail("Your safety code", KeyDisplay::new(grouped).text_size(px(18.)).text_center()))
                .when(verified, |body| body.child(Hint::new("You verified this contact’s safety code.")))
                .when(!verified, |body| body
                    .child(Field::new("Safety code from your contact", self.form_input(TextField::SafetyCode, "safety-code-live", "", cx)))
                    .when_some(self.direct.safety_error.clone(), |body, error| body.child(FormError::new(error))))
                .child(actions()
                    .child(Button::new("safety-close-live").label(if verified { "Close" } else { "Cancel" })
                        .on_click(cx.listener(|app, _, _, cx| app.close_modal(cx))))
                    .when(!verified, |row| row.child(Button::new("safety-verify-live").primary().label("Verify safety code")
                        .on_click(cx.listener(|app, _, _, cx| app.verify_direct_safety(cx))))));
        } else {
            body = body.child(Hint::new(status.unwrap_or_else(|| "Connect to this contact’s server to see the safety code.".into())));
        }
        (Some("shield-check"), "Compare safety codes".into(),
            Some(format!("Ask {name} to open this conversation on the same server and share their code through a trusted channel.")),
            body.into_any_element())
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
            Modal::CropPicture => !self.live.as_ref().is_some_and(|live| live.account.picture_busy),
            Modal::CreateChannel => !self.channel_editor.as_ref().is_some_and(|editor| editor.busy()),
            Modal::DeleteChannel(_) => !self.channel_delete.busy(),
            Modal::MemberAction => self.member_dialog_dismissible(),
            Modal::Poke => self.poke_dialog_dismissible(),
            Modal::DeleteMessage => !self.chat.room.as_ref().is_some_and(|room| room.acting),
            Modal::SignOut => !self.identity_ui.signing_out,
            _ => true,
        }
    }

    fn chat_media_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let Some(viewer) = self.chat.viewer.as_ref() else {
            return (None, "Attachment".into(), None, div().into_any_element());
        };
        let file = viewer.read(cx).file.clone();
        let title = file.info.name.clone();
        let body = column().child(viewer.clone()).child(actions().child(
            Button::new("save-viewer-file").icon("download").label("Download")
                .on_click(cx.listener(move |app, _, _, cx| app.save_chat_attachment(file.clone(), cx))),
        ));
        (None, title, None, body.into_any_element())
    }

    fn delete_message_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let room = self.chat.room.as_ref();
        let id = room.and_then(|room| room.delete.clone());
        let busy = room.is_some_and(|room| room.acting);
        let demo = matches!(self.modal, Some(Modal::DeleteDemoMessage { .. }));
        let body = column()
            .when_some(room.and_then(|room| room.error.clone()), |body, error| body.child(FormError::new(error)))
            .child(actions()
                .child(Button::new("cancel-delete-message").label("Cancel").disabled(busy)
                    .on_click(cx.listener(|app, _, _, cx| app.close_modal(cx))))
                .child(Button::new("confirm-delete-message").destructive().label("Delete message").disabled(busy || (id.is_none() && !demo))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(Modal::DeleteDemoMessage { index, direct }) = app.modal {
                            let messages = if direct { &mut app.direct_messages } else { &mut app.messages };
                            if index < messages.len() {
                                messages.remove(index);
                            }
                            app.close_modal(cx);
                        } else if let Some(id) = &id {
                            app.chat_action("message.delete", serde_json::json!({ "messageId": id }), cx);
                        }
                    }))));
        (None, "Delete message?".into(), Some("This removes the message and its attachments.".into()), body.into_any_element())
    }

    /// The Create channel dialog's parent picker: top level, or any channel.
    fn parent_select(&self, cx: &mut Context<Self>) -> Select {
        let options: Vec<SharedString> = std::iter::once(SharedString::from("Top level")).chain(self.channels.iter().map(|channel| channel.name.clone())).collect();
        let selected = self.choices.get("new-parent").copied().unwrap_or(0).min(options.len() - 1);
        Select::new("new-parent", options).selected(Some(selected)).on_select(cx.listener(|this, index: &usize, _, cx| {
            this.choices.insert("new-parent".into(), *index);
            cx.notify();
        }))
    }

    /// Confirms signing out of this device.
    fn sign_out_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let busy = self.identity_ui.signing_out;
        (
            Some("log-out"),
            "Sign out of this device?".into(),
            Some("This disconnects every server and removes your identity from this device. Export an encrypted backup first, or you won’t be able to use this identity again.".into()),
            actions()
                .child(Button::new("sign-out-cancel").label("Cancel").disabled(busy).on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                .child(
                    Button::new("sign-out-confirm")
                        .destructive()
                        .label(if busy { "Signing out…" } else { "Sign out" })
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| this.sign_out(cx))),
                )
                .into_any_element(),
        )
    }

    /// `ServerContextMenu`'s "Remove server?" confirmation.
    fn remove_server_dialog(&self, index: usize, cx: &mut Context<Self>) -> DialogParts {
        let name = self.server_rows().get(index).map(|server| server.name.to_string()).unwrap_or_default();
        (
            None,
            "Remove server?".into(),
            Some(name),
            column()
                .child(Hint::new("Removes the server from this list and forgets its saved sign-in on this device. You can connect to it again later."))
                .child(
                    actions()
                        .child(Button::new("remove-server-cancel").label("Cancel").on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                        .child(
                            Button::new("remove-server-confirm")
                                .destructive()
                                .label("Remove server")
                                .on_click(cx.listener(move |this, _, _, cx| this.remove_server(index, cx))),
                        ),
                )
                .into_any_element(),
        )
    }

    /// `ConnectionInfo.svelte`: where a server is and how its connection is going.
    fn connection_info_dialog(&self, index: usize, cx: &mut Context<Self>) -> DialogParts {
        let server = self.live.as_ref().and_then(|live| live.servers.get(index));
        let Some(server) = server else {
            return (Some("cable"), "Connection info".into(), None, Hint::new("This server is no longer in the list.").into_any_element());
        };
        let certificate = match &server.saved.trust {
            korero_client::Trust::Public => "Trusted by this computer’s certificate store".to_owned(),
            korero_client::Trust::Pinned { fingerprint } => format!("Pinned certificate {}", fingerprint.display()),
        };
        let status: SharedString = server.status().unwrap_or_else(|| "Connected".into());
        let snapshot = server.snapshot();
        let channel = snapshot.and_then(|s| Some(s.channel(s.channel_id.as_deref()?)?.name.clone()));
        (
            Some("cable"),
            server.saved.name.clone(),
            Some(server.saved.origin.to_string()),
            column()
                .child(detail("Status", div().child(status)))
                .when_some(channel, |this, channel| this.child(detail("Voice channel", div().child(channel))))
                .when_some(snapshot.and_then(|s| s.total_users), |this, total| this.child(detail("People on the server", div().child(total.to_string()))))
                .child(detail("Server ID", KeyDisplay::new(server.saved.server_id.clone())))
                .child(detail("Certificate", div().text_size(text_small()).child(certificate)))
                .child(actions().child(Button::new("connection-info-done").primary().label("Done").on_click(cx.listener(|this, _, _, cx| this.close_modal(cx)))))
                .into_any_element(),
        )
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
                        .child(Button::new("volume-reset").label("Reset to 100%").on_click(cx.listener(|this, _, _, cx| {
                            if let Some((account, _)) = this.audio_ui.member_volume.clone() {
                                this.set_member_volume(&account, 100, true, cx);
                            }
                        })))
                        .child(Button::new("volume-done").primary().label("Done").on_click(cx.listener(|this, _, _, cx| this.close_modal(cx)))),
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
                .when_some(page.and_then(|page| page.revoke_error.clone()), |this, error| this.child(FormError::new(error)))
                .child(
                    actions()
                        .child(
                            Button::new("revoke-cancel")
                                .when(revoking, |this| this.opacity(0.5))
                                .label("Cancel")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !revoking {
                                        this.choose_revoke(None, cx);
                                    }
                                })),
                        )
                        .child(
                            Button::new("revoke-confirm").destructive()
                                .when(revoking, |this| this.opacity(0.5))
                                .label(if revoking { "Revoking…" } else { "Revoke" })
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
                    .child(Field::new("Server address or invitation link", TextInput::new("demo-address").placeholder("example.com:8443")))
                    .child(self.check("connect.remember", "Save this server address", cx))
                    .child(Button::new("connect-submit").primary().w_full().label("Connect").trailing_icon("arrow-right"))
                    .into_any_element(),
            );
        };
        let connect = &live.connect;
        let busy = connect.busy;
        let error = connect.error.clone();
        let submit_label = if busy { connect.busy_label() } else { "Connect" };
        let form = || div().flex().flex_col().gap(px(12.)).when_some(error.clone(), |this, error| this.child(FormError::new(error)));
        match &connect.step {
            ConnectStep::Trust { contact, previous } => {
                let title = if previous.is_some() { "Server certificate changed" } else { "Trust this server?" };
                let fingerprint = |label: &'static str, value: String| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(div().text_size(text_small()).text_color(muted_foreground()).child(label))
                        .child(KeyDisplay::new(value))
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
                                .child(Button::new("trust-back").label("Back").on_click(cx.listener(|this, _, _, cx| this.connect_back(cx))))
                                .child(
                                    Button::new("trust-approve").primary()
                                        .label("Trust and continue")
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
                            this.child(Field::new("Server setup token", self.form_input(TextField::SetupToken, "setup-token", "", cx)))
                                .child(Hint::new("Enter the token to claim ownership, or leave it blank to connect as a member."))
                        })
                        .when(password_field, |this| this.child(Field::new("Server password", self.form_input(TextField::ServerPassword, "server-password", "", cx))))
                        .when(invitation_field, |this| this.child(Field::new("Invitation code", self.form_input(TextField::InvitationCode, "invitation-code", "", cx))))
                        .child(
                            actions()
                                .child(Button::new("access-back").label("Back").on_click(cx.listener(|this, _, _, cx| this.connect_back(cx))))
                                .child(
                                    Button::new("access-submit").primary()
                                        .label(if busy { connect.busy_label() } else if claiming { "Set up server" } else { "Connect" })
                                        .trailing_icon("arrow-right")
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
                .when_some(live.connect.error.clone(), |this, error| this.child(FormError::new(error)))
                .child(Field::new("Server address or invitation link", self.form_input(TextField::ServerAddress, "server-address", "example.com:8443", cx)))
                .child(crate::components::Checkbox::new("connect-remember", "Save this server address", remember).on_toggle(cx.listener(|this, _: &bool, _, cx| {
                    if let Some(live) = this.live.as_mut() {
                        live.connect.remember = !live.connect.remember;
                    }
                    cx.notify();
                })))
                .child(
                    Button::new("connect-submit").primary()
                        .w_full()
                        .label(if busy { live.connect.busy_label() } else { "Connect" })
                        .trailing_icon("arrow-right")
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
                .when_some(error, |this, error| this.child(FormError::new(error)))
                .child(Field::new("Account provider", self.form_input(TextField::AccountProvider, "account-provider", "account.korero.chat", cx)))
                .child(Field::new("Username", self.form_input(TextField::AccountUsername, "account-username", "", cx)))
                .child(Field::new("Password", self.form_password(TextField::AccountPassword, "account-password", cx)))
                .child(
                    div().flex().child(
                        Button::new("forgot").link()
                            .px_0()
                            .label("Forgot password?")
                            .on_click(cx.listener(|this, _, _, cx| this.hosted_unavailable(cx))),
                    ),
                )
                .child(
                    actions()
                        .child(
                            Button::new("create-account")
                                .label("Create account")
                                .on_click(cx.listener(|this, _, _, cx| this.hosted_unavailable(cx))),
                        )
                        .child(
                            Button::new("sign-in").primary()
                                .label("Sign in")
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
                            Button::new("continue-local")
                                .w_full()
                                .label("Continue without an account")
                                .on_click(cx.listener(|this, _, _, cx| this.continue_without_account(cx))),
                        )
                        .child(Hint::new("Your private key is stored on this device.").text_center())
                        .child(Button::new("link-device").w_full().label("Link from another device").on_click(cx.listener(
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
                .when_some(error, |this, error| this.child(FormError::new(error)))
                .child(Field::new("Username", self.form_input(TextField::DisplayName, "local-username", "", cx)))
                .child(self.check("identity.useBackup", "Use an identity backup", cx))
                .when(importing, |this| {
                    this.child(Field::new(
                        "Identity backup",
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                Button::new("identity-backup").small()
                                    .label("Choose file…")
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
                    .child(Field::new("Backup passphrase", self.form_input(TextField::IdentityPassphrase, "identity-passphrase", "", cx)))
                })
                .child(
                    actions()
                        .child(
                            Button::new("identity-back")
                                .label("Back")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(live) = this.live.as_mut() {
                                        live.identity_error = None;
                                    }
                                    this.open_modal(Modal::SignIn, cx);
                                })),
                        )
                        .child(
                            Button::new("identity-continue").primary()
                                .label(if busy { "Saving…" } else { "Continue" })
                                .on_click(cx.listener(|this, _, _, cx| this.submit_local_identity(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}
