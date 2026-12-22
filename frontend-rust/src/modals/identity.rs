use crate::i18n::t;
use gpui::{div, img, prelude::*, px, Context, Div, IntoElement};

use korero_client::hosted::DEFAULT_PROVIDER;

use super::{actions, DialogParts};
use crate::app::{KoreroApp, TextField};
use crate::components::{Button, Field, FormError, FormStatus, Hint, KeyDisplay};
use crate::state::identity::AccountStep;
use crate::theme::*;

impl KoreroApp {
    pub(super) fn sign_in_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let step = self.identity_ui.step;
        let busy = self.identity_busy();
        let hosted = self.live.as_ref().is_some_and(|live| live.hosted.is_some());
        let (title, description, submit, submitting, back) = match step {
            AccountStep::SignIn => (
                t("account.titleSignIn"), t("account.description"),
                t("account.signIn"), t("account.signingIn"), t("account.createAccount"),
            ),
            AccountStep::Create => (
                t("account.titleCreate"), t("account.description"),
                t("account.createAccount"), t("account.creating"), t("account.backToSignIn"),
            ),
            AccountStep::Reset => (
                t("account.resetPassword"), t("account.resetDescription"),
                t("account.resetPassword"), t("account.resetting"), t("account.backToSignIn"),
            ),
            AccountStep::Migrate => (
                if hosted { t("account.titleTransfer") } else { t("account.titleConvert") },
                t("account.descriptionMigrate"),
                if hosted { t("account.transfer") } else { t("account.createAccount") },
                if hosted { t("account.transferring") } else { t("account.creating") },
                t("common.cancel"),
            ),
        };
        (
            Some("fingerprint"),
            title.into(),
            Some(description.into()),
            self.identity_dialog_content()
                .child(Field::new(
                    if hosted && step == AccountStep::Migrate { t("account.newProvider") } else { t("account.provider") },
                    self.form_input(TextField::AccountProvider, "account-provider", DEFAULT_PROVIDER, cx),
                ))
                .child(Field::new(t("identity.username"), self.form_input(TextField::AccountUsername, "account-username", "", cx)))
                .when(step == AccountStep::Reset, |this| this.child(Field::new(
                    t("account.recoveryCode"), self.form_password(TextField::RecoveryCode, "account-recovery-code", cx),
                )))
                .child(Field::new(
                    if step == AccountStep::Reset { t("account.newPassword") } else { t("account.password") },
                    self.form_password(TextField::AccountPassword, "account-password", cx),
                ))
                .when(step == AccountStep::Reset, |this| this.child(Field::new(
                    t("account.confirmNewPassword"), self.form_password(TextField::AccountPasswordConfirmation, "account-password-confirm", cx),
                )))
                .when(step == AccountStep::SignIn, |this| this.child(div().flex().child(
                    Button::new("forgot").link().px_0().label(t("account.forgotPassword")).disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| this.show_account_setup(AccountStep::Reset, cx))),
                )))
                .when(step == AccountStep::Create, |this| this.children(self.identity_backup_fields(cx)))
                .child(actions()
                    .child(Button::new("account-back").label(back).disabled(busy).on_click(cx.listener(move |this, _, _, cx| match step {
                        AccountStep::Migrate => this.cancel_account_migration(cx),
                        AccountStep::SignIn => this.show_account_setup(AccountStep::Create, cx),
                        _ => this.show_account_setup(AccountStep::SignIn, cx),
                    })))
                    .child(Button::new("sign-in").primary().label(if busy { submitting } else { submit }).disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| this.submit_hosted_account(cx)))),
                )
                .when(matches!(step, AccountStep::SignIn | AccountStep::Create), |this| this.child(
                    div().flex().flex_col().gap(px(8.)).mt(px(4.)).pt(px(16.)).border_t_1().border_color(border())
                        .child(Button::new("continue-local").w_full().label(t("account.continueLocal")).disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.continue_without_account(cx);
                                if this.active_field == Some(TextField::DisplayName) {
                                    window.focus(&this.focus, cx);
                                }
                            })))
                        .child(Hint::new(t("account.localHint")).text_center())
                        .child(Button::new("link-device").w_full().label(t("deviceLink.import.title")).disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.show_device_link_import(cx);
                                if this.active_field == Some(TextField::DeviceLinkPayload) {
                                    window.focus(&this.focus, cx);
                                }
                            }))),
                ))
                .into_any_element(),
        )
    }

    pub(super) fn local_identity_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let busy = self.identity_busy();
        (
            Some("fingerprint"),
            t("identity.local.title").into(),
            Some(t("native.modals.identity.thisDeviceStoresYourPrivate").into()),
            self.identity_dialog_content()
                .child(Field::new(t("identity.username"), self.form_input(TextField::DisplayName, "local-username", "", cx)))
                .children(self.identity_backup_fields(cx))
                .child(actions()
                    .child(Button::new("identity-back").label(t("settings.nav.back")).disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| this.show_account_setup(AccountStep::SignIn, cx))))
                    .child(Button::new("identity-continue").primary().label(if busy { t("common.saving") } else { t("common.continue") }).disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| this.submit_local_identity(cx)))),
                )
                .into_any_element(),
        )
    }

    fn identity_backup_fields(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let busy = self.identity_busy();
        let mut fields = vec![self.check("identity.useBackup", t("identity.local.useBackup"), cx).disabled(busy).into_any_element()];
        if self.checks.contains("identity.useBackup") {
            let backup = self.live.as_ref().and_then(|live| live.backup_name.clone());
            fields.push(Field::new(t("identity.local.backup"), div().flex().items_center().gap(px(8.))
                .child(Button::new("identity-backup").small().label(t("native.modals.identity.chooseFile")).disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.choose_identity_backup(cx))))
                .child(div().min_w_0().truncate().text_size(text_small()).text_color(muted_foreground())
                    .child(backup.unwrap_or_else(|| t("native.modals.identity.noFileChosen").into()))))
                .into_any_element());
            fields.push(Field::new(t("identity.local.passphrase"), self.form_password(TextField::IdentityPassphrase, "identity-passphrase", cx)).into_any_element());
        }
        fields
    }

    fn identity_dialog_content(&self) -> Div {
        let error = self.live.as_ref().and_then(|live| live.identity_error.clone());
        div().flex().flex_col().gap(px(12.)).when_some(error, |this, error| this.child(FormError::new(error)))
    }

    pub(super) fn device_link_import_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let busy = self.identity_busy();
        (
            Some("smartphone"),
            t("deviceLink.import.title").into(),
            Some(t("native.modals.identity.openQrCodeImageOr").into()),
            self.identity_dialog_content()
                .child(div().flex().child(Button::new("open-link-image").label(t("native.modals.identity.openQrCodeImage")).disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.choose_link_image(cx)))))
                .child(Field::new(t("native.modals.identity.deviceLink"), self.form_input(TextField::DeviceLinkPayload, "device-link-payload", t("native.modals.identity.koreroLink1"), cx)))
                .child(Field::new(t("deviceLink.code"), self.form_input(TextField::DeviceLinkCode, "device-link-code", t("native.modals.identity.xxxxXxxxXxxxXxxx"), cx)))
                .child(actions()
                    .child(Button::new("link-back").label(t("settings.nav.back")).disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| this.show_account_setup(AccountStep::SignIn, cx))))
                    .child(Button::new("link-submit").primary().label(if busy { t("deviceLink.import.linking") } else { t("deviceLink.import.link") }).disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| this.submit_device_link(cx)))),
                )
                .into_any_element(),
        )
    }

    pub(super) fn device_link_export_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let busy = self.identity_busy();
        let mut body = self.identity_dialog_content();
        let mut buttons = actions();
        if let Some(preview) = &self.identity_ui.link {
            let pixels = u32::from(preview.image.size(0).width) as f32;
            body = body
                .child(div().flex().justify_center().child(img(preview.image.clone()).size(px(pixels))))
                .child(KeyDisplay::new(preview.link.code.clone()).text_size(px(20.)).text_center())
                .when(self.identity_ui.copied, |this| this.child(FormStatus::new(t("native.modals.identity.copiedToClipboard"))));
            let payload = preview.link.payload.clone();
            let code = preview.link.code.clone();
            buttons = buttons
                .child(Button::new("copy-link").label(t("native.modals.identity.copyDeviceLink"))
                    .on_click(cx.listener(move |this, _, _, cx| this.copy_identity_text(payload.clone(), cx))))
                .child(Button::new("copy-link-code").label(t("native.modals.identity.copyLinkCode"))
                    .on_click(cx.listener(move |this, _, _, cx| this.copy_identity_text(code.clone(), cx))));
        } else if busy {
            body = body.child(FormStatus::new(t("deviceLink.export.preparing")));
        }
        (
            Some("smartphone"),
            t("deviceLink.export.title").into(),
            Some(t("native.modals.identity.scanQrCodeOnOther").into()),
            body.child(buttons.child(Button::new("link-done").primary().label(t("common.done")).disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))).into_any_element(),
        )
    }

    pub(super) fn recovery_code_dialog(&self, cx: &mut Context<Self>) -> DialogParts {
        let busy = self.identity_busy();
        let code = self.identity_ui.recovery_code.clone();
        let description = if code.is_some() {
            t("native.modals.identity.saveThisCodeSomewhereSafe")
        } else {
            t("native.modals.identity.creatingRecoveryCodeReplacesAny")
        };
        let submit = match &code {
            Some(code) => {
                let code = code.clone();
                Button::new("copy-recovery-code").primary().label(if self.identity_ui.copied { t("native.modals.identity.recoveryCodeCopied") } else { t("settings.account.copyRecoveryCode") })
                    .on_click(cx.listener(move |this, _, _, cx| this.copy_identity_text(code.clone(), cx)))
            }
            None => Button::new("make-recovery-code").primary().label(if busy { t("common.saving") } else { t("settings.account.createRecoveryCode") }).disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.create_recovery_code(cx))),
        };
        (
            Some("key-round"),
            t("account.recoveryCode").into(),
            Some(description.into()),
            self.identity_dialog_content()
                .when_some(code.clone(), |this, code| this.child(KeyDisplay::new(code).text_center()))
                .child(actions()
                    .child(Button::new("recovery-done").label(if code.is_some() { t("common.done") } else { t("common.cancel") }).disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))))
                    .child(submit),
                )
                .into_any_element(),
        )
    }
}
