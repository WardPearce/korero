//! The Account page: the identity on this device (formerly the Identity page) and the focused
//! server's profile, picture and sessions.

use crate::i18n::{t, t_with};
use std::{cell::Cell, rc::Rc};

use gpui::{canvas, div, img, prelude::*, px, relative, AnyElement, Context, FontWeight, IntoElement, MouseButton, ObjectFit, SharedString};

use crate::app::{KoreroApp, Modal, SliderKind, TextField};
use crate::components::{Avatar, Badge, Button, Card, DialogActions, Field, FormError, FormStatus, Heading, HeadingIcon, Hint, KeyDisplay, Notice, Page, SettingsRow};
use crate::state::account::format_time;
use crate::state::identity::{AccountStep, MIN_PASSPHRASE};
use crate::theme::*;

impl KoreroApp {
    pub(super) fn account_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.live.is_none() {
            return self.demo_account_page(cx).into_any_element();
        }
        self.sync_account_page(cx);
        Page::new("user-round", t("settings.account.title"))
            .id("account-content")
            .children(self.identity_cards(cx))
            .children(self.server_cards(cx))
            .into_any_element()
    }

    /// Identity, Link a phone, Encrypted backup, Account provider and Recovery code.
    fn identity_cards(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let live = self.live.as_ref().unwrap();
        let Some(public_key) = live.identity.as_ref().map(|identity| identity.public_key()) else { return Vec::new() };
        let name = live.username().to_owned();
        let hosted = live.hosted.as_ref();
        let identity_hint = hosted.map(|profile| t_with("settings.identity.hostedBy", &[("host", &profile.account.origin().as_str().trim_start_matches("https://"))]))
            .unwrap_or_else(|| t("native.settings.account.storedOnThisDevice").into());
        let ui = &self.identity_ui;
        let busy = self.identity_actions_busy();
        let passphrase = self.field_text(TextField::ExportPassphrase);
        let can_export = !busy && passphrase.chars().count() >= MIN_PASSPHRASE;

        let identity = Card::new()
            .child(SettingsRow::new(
                Heading::new(name).hint(identity_hint),
                Button::new("sign-out").icon("log-out").label(t("settings.account.signOut")).disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.open_modal(Modal::SignOut, cx))),
            ))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(t("settings.identity.publicKey")))
            .child(KeyDisplay::new(public_key))
            .when_some(hosted.and_then(|hosted| hosted.error.clone()), |this, error| this.child(FormError::new(error)));

        let link = Card::new().child(SettingsRow::new(
            Heading::new(t("settings.identity.linkPhone")).hint(if hosted.is_some() {
                t("native.settings.account.signInOnAnotherDevice")
            } else {
                t("native.settings.account.bringYourIdentitySavedServers")
            }),
            Button::new("link-phone").primary().icon("smartphone").label(t("settings.identity.showLinkCode")).disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.show_device_link(cx))),
        ));

        let backup = Card::new()
            .child(Heading::new(t("settings.identity.backup")).hint(t("settings.identity.backupHint")))
            .child(Field::new(t("settings.identity.passphrase"), self.form_password(TextField::ExportPassphrase, "export-passphrase", cx)))
            .child(div().flex().child(
                Button::new("export")
                    .label(if ui.exporting { t("settings.identity.exporting") } else { t("settings.identity.export") })
                    .disabled(!can_export)
                    .on_click(cx.listener(|this, _, _, cx| this.export_identity(cx))),
            ))
            .when_some(ui.export_status.clone(), |this, status| this.child(FormStatus::new(status)))
            .when_some(ui.export_error.clone(), |this, error| this.child(FormError::new(error)));

        let provider = Card::new().child(SettingsRow::new(
            if hosted.is_some() {
                Heading::new(t("account.provider")).hint(t("native.settings.account.moveYourIdentitySavedServers"))
            } else {
                Heading::new(t("settings.account.hostedAccount")).hint(t("native.settings.account.syncYourIdentitySavedServers"))
            },
            Button::new("transfer").label(if hosted.is_some() { t("account.titleTransfer") } else { t("account.titleConvert") })
                .disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.show_account_setup(AccountStep::Migrate, cx))),
        ));

        let recovery = Card::new().child(SettingsRow::new(
            Heading::new(t("account.recoveryCode")).hint(t("settings.account.recoveryHint")),
            Button::new("recovery").label(t("settings.account.createRecoveryCode")).disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.open_modal(Modal::RecoveryCode, cx))),
        ));

        let mut cards = vec![identity.into_any_element(), link.into_any_element(), backup.into_any_element(), provider.into_any_element()];
        if hosted.is_some() {
            cards.push(recovery.into_any_element());
        }
        cards
    }

    /// Server profile, Profile picture and Server sessions, for the focused server.
    fn server_cards(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(snapshot) = self.focused_snapshot() else {
            return vec![Notice::new(t("native.settings.account.connectToVoiceServerTo")).into_any_element()];
        };
        let display_name = snapshot.account.display_name.clone();
        let page = &self.live.as_ref().unwrap().account;
        let server = self.server_name();
        let draft = self.field_text(TextField::ProfileName);
        let can_save = !page.saving && !draft.trim().is_empty() && draft.trim() != display_name;

        let profile = Card::new()
            .child(SettingsRow::new(
                Heading::new(t("settings.account.serverProfile")).hint(server.clone()),
                Button::new("disconnect").icon("arrow-down-left").label(t("settings.account.disconnect")).on_click(cx.listener(|this, _, _, cx| {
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
                    .child(div().flex_1().min_w(px(240.)).child(Field::new(t("settings.account.displayName"), self.form_input(TextField::ProfileName, "profile-name", "", cx))))
                    .child(
                        Button::new("save-name")
                            .primary()
                            .label(if page.saving { t("common.saving") } else { t("settings.account.saveName") })
                            .disabled(!can_save)
                            .on_click(cx.listener(|this, _, _, cx| this.save_display_name(cx))),
                    ),
            )
            .when_some(page.status.clone(), |this, status| this.child(FormStatus::new(status)))
            .when_some(page.error.clone(), |this, error| this.child(FormError::new(error)));

        let has_picture = page.picture.is_some();
        let picture_pending = page.picture_picking || page.picture_busy;
        let picture = Card::new()
            .child(Heading::new(t("native.settings.account.profilePicture")).hint(t("native.settings.account.pngJpegOrWebpUp")))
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
                            .label(if page.picture_busy { t("native.settings.account.updating") } else if page.picture_picking { t("native.settings.account.opening") } else { t("settings.notifications.soundFile.replace") })
                            .disabled(picture_pending)
                            .on_click(cx.listener(|this, _, _, cx| this.replace_picture(cx))),
                    )
                    .child(
                        Button::new("remove-picture")
                            .ghost()
                            .icon("trash-2")
                            .label(t("settings.appearance.remove"))
                            .disabled(picture_pending || !has_picture)
                            .on_click(cx.listener(|this, _, _, cx| this.remove_picture(cx))),
                    ),
            )
            .when_some(page.picture_status.clone(), |this, status| this.child(FormStatus::new(status)))
            .when_some(page.picture_error.clone(), |this, error| this.child(FormError::new(error)));

        let busy = page.loading || page.revoke.is_some();
        let mut sessions = Card::new().child(SettingsRow::new(
            Heading::new(t("settings.account.sessions.title")).hint(server),
            Button::new("sessions-refresh").label(t("common.refresh")).disabled(busy).on_click(cx.listener(|this, _, _, cx| this.load_sessions(cx))),
        ));
        if page.loading {
            sessions = sessions.child(Hint::new(t("settings.account.sessions.loading")));
        } else if let Some(error) = page.load_error.clone() {
            sessions = sessions.child(FormError::new(error));
        } else if page.sessions.is_empty() {
            sessions = sessions.child(Hint::new(t("settings.account.sessions.empty")));
        } else {
            sessions = sessions.children(page.sessions.iter().enumerate().map(|(index, session)| {
                let target = session.clone();
                session_row(
                    index,
                    session.device_name.clone().into(),
                    session.current,
                    vec![t_with("settings.account.sessions.lastActive", &[("date", &format_time(session.last_active))]), format!("Signed in {}", format_time(session.created_at))],
                )
                .child(Button::new(("revoke", index)).label(t("settings.account.sessions.revoke")).on_click(cx.listener(move |this, _, _, cx| this.choose_revoke(Some(target.clone()), cx))))
            }));
        }
        if page.revoked {
            sessions = sessions.child(FormStatus::new(t("settings.account.sessions.revoked")));
        }
        vec![profile.into_any_element(), picture.into_any_element(), sessions.into_any_element()]
    }

    pub(crate) fn picture_crop_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(page) = self.live.as_ref().map(|live| &live.account) else { return div().into_any_element() };
        let Some(crop) = &page.picture_crop else { return div().into_any_element() };
        let (width, height) = crop.dimensions();
        let region = crop.region();
        let side = region.side as f32;
        let busy = page.picture_busy;
        let error = page.picture_error.clone();
        let preview_width = Rc::new(Cell::new(px(0.)));
        let measured = preview_width.clone();
        let guide = gpui::white().opacity(0.35);
        let preview = div().id("picture-crop-preview")
            .relative().w_full().max_w(px(320.)).aspect_ratio(1.)
            .rounded(radius_md()).overflow_hidden().bg(background())
            .child(img(crop.preview.clone()).absolute().object_fit(ObjectFit::Fill)
                .left(relative(-(region.x as f32) / side)).top(relative(-(region.y as f32) / side))
                .w(relative(width as f32 / side)).h(relative(height as f32 / side)))
            .children([1. / 3., 2. / 3.].into_iter().flat_map(|offset| [
                div().absolute().left(relative(offset)).top_0().bottom_0().w(px(1.)).bg(guide),
                div().absolute().top(relative(offset)).left_0().right_0().h(px(1.)).bg(guide),
            ]))
            .child(div().absolute().inset_0().rounded(radius_md()).border_1().border_color(border()))
            .child(canvas(move |bounds, _, _| measured.set(bounds.size.width), |_, _, _, _| {}).absolute().inset_0())
            .when(!busy, |preview| preview.cursor(gpui::CursorStyle::OpenHand).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, _| this.start_picture_drag(event.position, preview_width.get())),
            ));

        div().flex().flex_col().gap(space::LG)
            .child(div().flex().justify_center().child(preview))
            .child(self.slider_control(SliderKind::PictureZoom, t("native.settings.account.zoom"), cx))
            .when_some(error, |body, error| body.child(FormError::new(error)))
            .child(DialogActions::new()
                .child(div().flex_1().child(Button::new("picture-crop-reset").ghost().label(t("native.settings.account.reset")).disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.reset_picture_crop(cx)))))
                .child(Button::new("picture-crop-cancel").label(t("common.cancel")).disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                .child(Button::new("picture-crop-save").primary().label(if busy { t("native.settings.account.uploading") } else { t("native.settings.account.savePicture") }).disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.save_picture_crop(cx)))))
            .into_any_element()
    }

    /// The sample page shown in demo mode.
    fn demo_account_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let sessions = [
            ("Korero.chat desktop · Linux", "Signed in 2 Dec · Current session", true),
            ("Firefox · Windows", "Signed in 18 Nov · Last active yesterday", false),
            ("Korero.chat · Android", "Signed in 3 Oct · Last active 4 Dec", false),
        ];
        Page::new("user-round", t("settings.account.title"))
            .id("account-content")
            .child(
                Card::new()
                    .child(SettingsRow::new(Heading::new("ward").hint("Hosted by id.korero.chat"), Button::new("sign-out").icon("log-out").label(t("settings.account.signOut"))))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(t("settings.identity.publicKey")))
                    .child(KeyDisplay::new("MCowBQYDK2VwAyEAq4n9Ls0xF6tW2pB7cR1yD8eH3uJ5kM9vN2zQ4aX0sYc=")),
            )
            .child(
                Card::new()
                    .child(Heading::new(t("settings.identity.linkPhone")).hint(t("native.settings.account.signInOnAnotherDevice")))
                    .child(div().flex().child(Button::new("link-phone").primary().icon("smartphone").label(t("settings.identity.showLinkCode")))),
            )
            .child(
                Card::new()
                    .child(Heading::new(t("settings.identity.backup")).hint(t("settings.identity.backupHint")))
                    .child(Field::new(t("settings.identity.passphrase"), self.form_password(TextField::ExportPassphrase, "export-passphrase", cx)))
                    .child(div().flex().child(Button::new("export").label(t("settings.identity.export")).disabled(true))),
            )
            .child(
                Card::new()
                    .child(Heading::new(t("account.provider")).hint(t("settings.identity.moveHint")))
                    .child(div().flex().child(Button::new("transfer").label(t("account.titleTransfer")))),
            )
            .child(Card::new().child(SettingsRow::new(
                Heading::new(t("account.recoveryCode")).hint(t("settings.account.recoveryHint")),
                Button::new("recovery").label(t("settings.account.createRecoveryCode")),
            )))
            .child(
                Card::new()
                    .child(SettingsRow::new(Heading::new(t("settings.account.serverProfile")).hint(self.server_name()), Button::new("disconnect").icon("arrow-down-left").label(t("settings.account.disconnect"))))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_end()
                            .gap(space::MD)
                            .child(div().flex_1().min_w(px(240.)).child(Field::new(t("settings.account.displayName"), self.form_input(TextField::ProfileName, "profile-name", "Ward", cx))))
                            .child(Button::new("save-name").primary().label(t("settings.account.saveName"))),
                    ),
            )
            .child(
                Card::new()
                    .child(Heading::new(t("native.settings.account.profilePicture")).hint(t("native.settings.account.pngJpegOrWebpUp")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::LG)
                            .child(Avatar::new("Ward").size(64.))
                            .child(Button::new("replace-picture").icon("upload").label(t("settings.notifications.soundFile.replace")))
                            .child(Button::new("remove-picture").ghost().icon("trash-2").label(t("settings.appearance.remove"))),
                    ),
            )
            .child(
                Card::new().child(SettingsRow::new(Heading::new(t("settings.account.sessions.title")).hint(self.server_name()), Button::new("sessions-refresh").label(t("common.refresh")))).children(
                    sessions.iter().enumerate().map(|(index, (device, detail, current))| {
                        session_row(index, (*device).into(), *current, vec![(*detail).to_owned()])
                            .child(Button::new(("revoke", index)).small().label(t("settings.account.sessions.revoke")))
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
                                .when(current, |this| this.child(Badge::new(t("settings.account.sessions.current")).role(true))),
                        )
                        .children(details.into_iter().map(Hint::new)),
                ),
        )
}
