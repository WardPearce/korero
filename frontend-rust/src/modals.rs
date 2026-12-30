//! `Modal.svelte` and the dialogs built on it: connect, sign in, create/join/delete channel,
//! AFK message and safety-code verification.

mod identity;

use crate::i18n::{t, t_with};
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
                t("capture.title").into(),
                Some(t("capture.description").into()),
                self.screen_source_picker(cx),
            ),
            #[cfg(feature = "screen-share")]
            Modal::ScreenShare => (
                None,
                t("native.modals.shareScreen").into(),
                Some(t("native.modals.chooseWindowOrEntireDisplay").into()),
                self.screen_share_setup(cx),
            ),
            #[cfg(feature = "screen-share")]
            Modal::Camera => (
                None,
                t("native.modals.camera").into(),
                Some(t("screen.share.cameraDescription").into()),
                self.camera_setup(cx),
            ),
            Modal::Connect => self.connect_dialog(cx),
            Modal::SignIn => self.sign_in_dialog(cx),
            Modal::DeviceLinkImport => self.device_link_import_dialog(cx),
            Modal::DeviceLinkExport => self.device_link_export_dialog(cx),
            Modal::RecoveryCode => self.recovery_code_dialog(cx),
            Modal::CreateChannel if self.live.is_some() => (
                None,
                t("home.createTitle").into(),
                Some(t("home.createDescription").into()),
                self.live_channel_form(true, cx).into_any_element(),
            ),
            Modal::CreateChannel => (
                None,
                t("home.createTitle").into(),
                Some(t("home.createDescription").into()),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(Field::new(t("native.modals.channelName"), TextInput::new("new-channel-name")))
                    .child(Field::new(t("native.modals.description"), TextArea::new("", t("common.optional"), 2)))
                    .child(Field::new(t("native.modals.parentChannel"), self.parent_select(cx)))
                    .child(Field::new(t("native.modals.channelPassword"), TextInput::new("new-channel-password").placeholder(t("common.optional"))))
                    .child(Button::new("create-channel").primary().label(t("native.modals.createChannel")).w_full())
                    .into_any_element(),
            ),
            Modal::JoinPassword(id) => (
                Some("lock-keyhole"),
                t_with("home.joinNamed", &[("name", &self.channel(id).name)]),
                Some(t("home.passwordPrompt").into()),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(Field::new(t("native.modals.channelPassword"), self.form_input(TextField::ChannelPassword, "join-password", "", cx)))
                    .when_some(self.live.as_ref().and_then(|live| live.notice.clone()), |this, notice| this.child(FormError::new(notice)))
                    .child(
                        Button::new("join-submit").primary()
                            .w_full()
                            .label(t("native.modals.joinVoice"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let password = this.field_text(TextField::ChannelPassword);
                                this.join_voice(id, Some(password), cx);
                            })),
                    )
                    .into_any_element(),
            ),
            Modal::DeleteChannel(id) => (
                None,
                t("home.deleteTitle").into(),
                Some(t_with("home.deleteNamed", &[("name", &self.channel(id).name)])),
                column()
                    .children(self.channel_delete.feedback())
                    .child(actions()
                        .child(Button::new("delete-cancel").label(t("common.cancel")).disabled(self.channel_delete.busy())
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                        .child(Button::new("delete-confirm").destructive().label(t("native.modals.deleteChannel"))
                            .disabled(!self.can_delete_channel(id) || self.channel_delete.busy())
                            .on_click(cx.listener(|this, _, _, cx| this.delete_channel(cx)))))
                    .into_any_element(),
            ),
            Modal::DeleteTheme => (
                None,
                t("settings.appearance.deleteTitle").into(),
                Some(t_with("settings.appearance.deleteDescription", &[("name", &theme::default_theme().name)])),
                actions()
                    .child(Button::new("theme-delete-cancel").label(t("common.cancel")).on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                    .child(
                        Button::new("theme-delete-confirm").destructive()
                            .label(t("settings.appearance.deleteTheme"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.delete_edited_theme(cx);
                                this.close_modal(cx);
                            })),
                    )
                    .into_any_element(),
            ),
            Modal::AfkMessage => (
                None,
                t("voice.afkMessageTitle").into(),
                Some(t("voice.afkMessageDescription").into()),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(Field::new(t("voice.message"), self.form_input(TextField::AfkMessage, "afk-message", t("common.optional"), cx)))
                    .child(
                        Button::new("afk-submit").primary()
                            .w_full()
                            .label(if self.afk { t("voice.saveMessage") } else { t("voice.goAfk") })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_afk_message(cx);
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            ),
            Modal::TalkRequest => (
                None,
                t("voice.requestTalk").into(),
                Some(t("voice.talkRequestDescription").into()),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(Field::new(t("voice.message"), self.form_input(TextField::TalkMessage, "talk-message", t("common.optional"), cx)))
                    .child(
                        Button::new("talk-submit").primary()
                            .w_full()
                            .label(t("voice.sendTalkRequest"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.send_talk_request_form(cx);
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            ),
            Modal::UpdatePrompt => (
                None,
                t("settings.update.promptTitle").into(),
                Some(match &self.update.status {
                    crate::update::Status::Available { version, .. } => t_with("native.modals.koreroChatIsAvailableDownload", &[("version", &version)]).into(),
                    _ => t("native.modals.newVersionOfKoreroChat").into(),
                }),
                actions()
                    .child(Button::new("update-later").label(t("settings.update.later")).on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                    .child(Button::new("update-download-prompt").primary().label(t("native.modals.downloadUpdate")).on_click(cx.listener(|this, _, _, cx| {
                        this.open_update_download(cx);
                        this.close_modal(cx);
                    })))
                    .into_any_element(),
            ),
            Modal::LocalIdentity => self.local_identity_dialog(cx),
            Modal::RevokeSession => self.revoke_session_dialog(cx),
            Modal::CropPicture => (
                None,
                t("profilePicture.cropTitle").into(),
                Some(t("native.modals.dragImageToPositionIt").into()),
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
                t("native.modals.deleteMessage").into(),
                Some(t("native.modals.thisRemovesMessageFromConversation").into()),
                actions()
                    .child(Button::new("keep-direct").label(t("common.cancel")).on_click(cx.listener(|app, _, _, cx| app.close_modal(cx))))
                    .child(Button::new("delete-direct").label(t("native.modals.deleteMessage2")).destructive()
                        .on_click(cx.listener(|app, _, _, cx| app.delete_direct(cx))))
                    .into_any_element(),
            ),
            Modal::SafetyCode if self.live.is_some() => self.direct_safety_dialog(cx),
            Modal::SafetyCode => (
                Some("shield-check"),
                t("native.modals.compareSafetyCodes").into(),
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
                            .child(div().text_size(text_small()).text_color(muted_foreground()).child(t("native.modals.yourSafetyCode")))
                            .child(KeyDisplay::new("4821 0937 5512 8840 1265").text_size(px(18.)).text_center()),
                    )
                    .child(Field::new(t("dm.conversation.codeFromContact"), TextInput::new("safety-code").placeholder("0000 0000 0000 0000 0000")))
                    .child(
                        actions()
                            .child(Button::new("safety-cancel").label(t("common.cancel")).on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                            .child(Button::new("safety-verify").primary().label(t("native.modals.verifySafetyCode"))),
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
        let dialog = dialog.when(matches!(modal, Modal::ScreenShare | Modal::Camera), |dialog| {
            dialog.width(px(if self.screen_picker_open() { 896. } else { 568. }))
        });
        self.track_slider_drag(dialog, cx)
    }

    fn direct_safety_dialog(&self, cx: &mut Context<Self>) -> (Option<&'static str>, String, Option<String>, AnyElement) {
        let route = self.direct.safety_route.as_ref();
        let name = route.and_then(|route| self.contact(route)).map_or_else(|| t("native.modals.yourContact").into(), |contact| contact.name);
        let safety = route.and_then(|route| self.direct_safety(route));
        let status = route.and_then(|route| self.direct_peer_status(route));
        let mut body = column();
        if let Some((code, verified)) = safety {
            let grouped = code.as_bytes().chunks(4).map(|group| std::str::from_utf8(group).unwrap()).collect::<Vec<_>>().join(" ");
            body = body.child(detail(t("native.modals.yourSafetyCode"), KeyDisplay::new(grouped).text_size(px(18.)).text_center()))
                .when(verified, |body| body.child(Hint::new(t("native.modals.youVerifiedThisContactsSafety"))))
                .when(!verified, |body| body
                    .child(Field::new(t("dm.conversation.codeFromContact"), self.form_input(TextField::SafetyCode, "safety-code-live", "", cx)))
                    .when_some(self.direct.safety_error.clone(), |body, error| body.child(FormError::new(error))))
                .child(actions()
                    .child(Button::new("safety-close-live").label(if verified { t("native.modals.close") } else { t("common.cancel") })
                        .on_click(cx.listener(|app, _, _, cx| app.close_modal(cx))))
                    .when(!verified, |row| row.child(Button::new("safety-verify-live").primary().label(t("native.modals.verifySafetyCode"))
                        .on_click(cx.listener(|app, _, _, cx| app.verify_direct_safety(cx))))));
        } else {
            body = body.child(Hint::new(status.unwrap_or_else(|| t("native.modals.connectToThisContactsServer").into())));
        }
        (Some("shield-check"), t("native.modals.compareSafetyCodes").into(),
            Some(t_with("native.modals.askToOpenThisConversation", &[("name", &name)])),
            body.into_any_element())
    }
}

type DialogParts = (Option<&'static str>, String, Option<String>, AnyElement);

impl KoreroApp {
    /// Sign-in dialogs can't be dismissed until there is an identity to connect with.
    fn modal_dismissible(&self, modal: Modal) -> bool {
        match modal {
            // `dismissible={false}` in AccountSetup and LocalIdentitySetup.
            Modal::SignIn | Modal::LocalIdentity | Modal::DeviceLinkImport => false,
            Modal::Connect => !self.live.as_ref().is_some_and(|live| live.connect.busy),
            Modal::RevokeSession => !self.live.as_ref().is_some_and(|live| live.account.revoking),
            Modal::CropPicture => !self.live.as_ref().is_some_and(|live| live.account.picture_busy),
            Modal::CreateChannel => !self.channel_editor.as_ref().is_some_and(|editor| editor.busy()),
            Modal::DeleteChannel(_) => !self.channel_delete.busy(),
            Modal::MemberAction => self.member_dialog_dismissible(),
            Modal::Poke => self.poke_dialog_dismissible(),
            Modal::DeleteMessage => !self.chat.room.as_ref().is_some_and(|room| room.acting),
            Modal::SignOut | Modal::RecoveryCode | Modal::DeviceLinkExport => !self.identity_busy(),
            Modal::RemoveServer(index) => !self.removing_hosted_bookmark(index),
            _ => true,
        }
    }

    fn chat_media_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let Some(viewer) = self.chat.viewer.as_ref() else {
            return (None, t("native.modals.attachment").into(), None, div().into_any_element());
        };
        let file = viewer.read(cx).file.clone();
        let title = file.info.name.clone();
        let body = column().child(viewer.clone()).child(actions().child(
            Button::new("save-viewer-file").icon("download").label(t("native.modals.download"))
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
                .child(Button::new("cancel-delete-message").label(t("common.cancel")).disabled(busy)
                    .on_click(cx.listener(|app, _, _, cx| app.close_modal(cx))))
                .child(Button::new("confirm-delete-message").destructive().label(t("native.modals.deleteMessage2")).disabled(busy || (id.is_none() && !demo))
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
        (None, t("native.modals.deleteMessage").into(), Some(t("native.modals.thisRemovesMessageAndIts").into()), body.into_any_element())
    }

    /// The Create channel dialog's parent picker: top level, or any channel.
    fn parent_select(&self, cx: &mut Context<Self>) -> Select {
        let options: Vec<SharedString> = std::iter::once(SharedString::from(t("native.modals.topLevel"))).chain(self.channels.iter().map(|channel| channel.name.clone())).collect();
        let selected = self.choices.get("new-parent").copied().unwrap_or(0).min(options.len() - 1);
        Select::new("new-parent", options).selected(Some(selected)).on_select(cx.listener(|this, index: &usize, _, cx| {
            this.choices.insert("new-parent".into(), *index);
            cx.notify();
        }))
    }

    /// Confirms signing out of this device.
    fn sign_out_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let busy = self.identity_busy();
        let hosted = self.live.as_ref().is_some_and(|live| live.hosted.is_some());
        (
            Some("log-out"),
            t("native.modals.signOutOfThisDevice").into(),
            Some(if hosted {
                t("native.modals.thisDisconnectsEveryServerAnd")
            } else {
                t("native.modals.thisDisconnectsEveryServerChoose")
            }.into()),
            column()
                .when_some(self.identity_ui.sign_out_error.clone(), |this, error| this.child(FormError::new(error)))
                .child(actions()
                    .child(Button::new("sign-out-cancel").label(t("common.cancel")).disabled(busy).on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                    .child(
                        Button::new("sign-out-confirm")
                            .destructive()
                            .label(if busy { t("native.modals.signingOut") } else { t("settings.account.signOut") })
                            .disabled(self.identity_actions_busy())
                            .on_click(cx.listener(|this, _, _, cx| this.sign_out(cx))),
                    ),
                )
                .into_any_element(),
        )
    }

    /// `ServerContextMenu`'s "Remove server?" confirmation.
    fn remove_server_dialog(&self, index: usize, cx: &mut Context<Self>) -> DialogParts {
        let name = self.server_rows().get(index).map(|server| server.name.to_string()).unwrap_or_default();
        let removing = self.removing_hosted_bookmark(index);
        let error = self.live.as_ref().and_then(|live| live.hosted.as_ref()).and_then(|hosted| hosted.error.clone());
        (
            None,
            t("app.removeTitle").into(),
            Some(name),
            column()
                .child(Hint::new(t("native.modals.removesServerFromThisList")))
                .when_some(error, |this, error| this.child(FormError::new(error)))
                .child(
                    actions()
                        .child(Button::new("remove-server-cancel").label(t("common.cancel")).disabled(removing).on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                        .child(
                            Button::new("remove-server-confirm")
                                .destructive()
                                .label(if removing { t("app.removing") } else { t("app.removeServer") })
                                .disabled(removing)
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
            return (Some("cable"), t("member.connectionInfo").into(), None, Hint::new(t("native.modals.thisServerIsNoLonger")).into_any_element());
        };
        let certificate = match &server.saved.trust {
            korero_client::Trust::Public => t("native.modals.trustedByThisComputersCertificate").to_owned(),
            korero_client::Trust::Pinned { fingerprint } => t_with("native.modals.pinnedCertificate", &[("fingerprint", &fingerprint.display())]),
        };
        let status: SharedString = server.status().unwrap_or_else(|| t("app.status.online").into());
        let snapshot = server.snapshot();
        let channel = snapshot.and_then(|s| Some(s.channel(s.channel_id.as_deref()?)?.name.clone()));
        (
            Some("cable"),
            server.saved.name.clone(),
            Some(server.saved.origin.to_string()),
            column()
                .child(detail(t("native.modals.status"), div().child(status)))
                .when_some(channel, |this, channel| this.child(detail(t("native.modals.voiceChannel"), div().child(channel))))
                .when_some(snapshot.and_then(|s| s.total_users), |this, total| this.child(detail(t("native.modals.peopleOnServer"), div().child(total.to_string()))))
                .child(detail(t("native.modals.serverId"), KeyDisplay::new(server.saved.server_id.clone())))
                .child(detail(t("native.modals.certificate"), div().text_size(text_small()).child(certificate)))
                .child(actions().child(Button::new("connection-info-done").primary().label(t("common.done")).on_click(cx.listener(|this, _, _, cx| this.close_modal(cx)))))
                .into_any_element(),
        )
    }

    /// `MemberMenu`'s volume slider, as a dialog: how loud someone plays on this device.
    fn member_volume_dialog(&mut self, cx: &mut Context<Self>) -> DialogParts {
        let name = self.audio_ui.member_volume.as_ref().map(|(_, name)| name.clone()).unwrap_or_default();
        (
            Some("volume-2"),
            t_with("native.modals.volumeFor", &[("name", &name)]),
            Some(t("native.modals.onlyChangesHowLoudThey").into()),
            div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(self.slider_control(crate::app::SliderKind::MemberVolume, t("member.volume"), cx))
                .child(
                    actions()
                        .child(Button::new("volume-reset").label(t("native.modals.resetTo100")).on_click(cx.listener(|this, _, _, cx| {
                            if let Some((account, _)) = this.audio_ui.member_volume.clone() {
                                this.set_member_volume(&account, 100, true, cx);
                            }
                        })))
                        .child(Button::new("volume-done").primary().label(t("common.done")).on_click(cx.listener(|this, _, _, cx| this.close_modal(cx)))),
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
            Some(session) if session.current => t_with("settings.account.sessions.confirmCurrent", &[("server", &server)]),
            Some(session) => t_with("settings.account.sessions.confirm", &[("device", &session.device_name), ("date", &crate::state::account::format_time(session.created_at)), ("server", &server)]),
            None => String::new(),
        };
        let revoking = page.is_some_and(|page| page.revoking);
        (
            None,
            t("settings.account.sessions.confirmTitle").into(),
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
                                .label(t("common.cancel"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !revoking {
                                        this.choose_revoke(None, cx);
                                    }
                                })),
                        )
                        .child(
                            Button::new("revoke-confirm").destructive()
                                .when(revoking, |this| this.opacity(0.5))
                                .label(if revoking { t("settings.account.sessions.revoking") } else { t("settings.account.sessions.revoke") })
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
                t("connect.title").into(),
                Some(t("connect.description").into()),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(Field::new(t("connect.address"), TextInput::new("demo-address").placeholder("example.com:8443")))
                    .child(self.check("connect.remember", t("connect.saveAddress"), cx))
                    .child(Button::new("connect-submit").primary().w_full().label(t("connect.connect")).trailing_icon("arrow-right"))
                    .into_any_element(),
            );
        };
        let connect = &live.connect;
        let busy = connect.busy;
        let error = connect.error.clone();
        let submit_label = if busy { connect.busy_label() } else { t("connect.connect") };
        let form = || div().flex().flex_col().gap(px(12.)).when_some(error.clone(), |this, error| this.child(FormError::new(error)));
        match &connect.step {
            ConnectStep::Trust { contact, previous } => {
                let title = if previous.is_some() { t("connect.certificateChanged") } else { t("connect.trustServer") };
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
                        .child(div().child(t("connect.compareFingerprint")))
                        .when_some(*previous, |this, previous| this.child(fingerprint(t("connect.previousFingerprint"), previous.display())))
                        .child(fingerprint(t("connect.presentedFingerprint"), contact.fingerprint.display()))
                        .child(
                            actions()
                                .child(Button::new("trust-back").label(t("settings.nav.back")).on_click(cx.listener(|this, _, _, cx| this.connect_back(cx))))
                                .child(
                                    Button::new("trust-approve").primary()
                                        .label(t("connect.trustAndContinue"))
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
                            this.child(Field::new(t("connect.setupToken"), self.form_input(TextField::SetupToken, "setup-token", "", cx)))
                                .child(Hint::new(t("connect.setupTokenHint")))
                        })
                        .when(password_field, |this| this.child(Field::new(t("connect.serverPassword"), self.form_input(TextField::ServerPassword, "server-password", "", cx))))
                        .when(invitation_field, |this| this.child(Field::new(t("connect.invitationCode"), self.form_input(TextField::InvitationCode, "invitation-code", "", cx))))
                        .child(
                            actions()
                                .child(Button::new("access-back").label(t("settings.nav.back")).on_click(cx.listener(|this, _, _, cx| this.connect_back(cx))))
                                .child(
                                    Button::new("access-submit").primary()
                                        .label(if busy { connect.busy_label() } else if claiming { t("connect.setUpServer") } else { t("connect.connect") })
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
            t("connect.title").into(),
            Some(t("connect.description").into()),
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .when_some(live.connect.error.clone(), |this, error| this.child(FormError::new(error)))
                .child(Field::new(t("connect.address"), self.form_input(TextField::ServerAddress, "server-address", "example.com:8443", cx)))
                .child(crate::components::Checkbox::new("connect-remember", t("connect.saveAddress"), remember).on_toggle(cx.listener(|this, _: &bool, _, cx| {
                    if let Some(live) = this.live.as_mut() {
                        live.connect.remember = !live.connect.remember;
                    }
                    cx.notify();
                })))
                .child(
                    Button::new("connect-submit").primary()
                        .w_full()
                        .label(if busy { live.connect.busy_label() } else { t("connect.connect") })
                        .trailing_icon("arrow-right")
                        .on_click(cx.listener(|this, _, _, cx| this.connect_submit_address(cx))),
                )
                .into_any_element(),
        )
    }
}
