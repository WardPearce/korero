//! Chooses the identity used to connect to servers and drives the Account page's backup,
//! provider, recovery and device-link actions.

use crate::i18n::{t, t_with};
use std::path::Path;
use std::sync::Arc;

use gpui::{Context, PathPromptOptions, RenderImage};
use korero_client::device_link::{self, DeviceLink, LinkedIdentity};
use korero_client::hosted::{AccountPreferences, HostedAccount, HostedSession, DEFAULT_PROVIDER};
use korero_client::Identity;
use qrcodegen::{QrCode, QrCodeEcc};

use super::runtime::{run, runtime};
use super::store::{write_private, IdentityMode};
use crate::app::{KoreroApp, Modal, Route, RoomView, TextField};

pub const MIN_PASSPHRASE: usize = 12;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum AccountStep {
    #[default]
    SignIn,
    Create,
    Reset,
    Migrate,
}

pub struct LinkPreview {
    pub link: DeviceLink,
    pub image: Arc<RenderImage>,
}

#[derive(Default)]
pub struct IdentityUi {
    pub step: AccountStep,
    pub exporting: bool,
    pub export_status: Option<String>,
    pub export_error: Option<String>,
    pub sign_out_error: Option<String>,
    pub link: Option<LinkPreview>,
    pub recovery_code: Option<String>,
    pub copied: bool,
}

impl KoreroApp {
    pub fn identity_busy(&self) -> bool {
        self.live.as_ref().is_some_and(|live| live.identity_busy)
    }

    pub fn identity_actions_busy(&self) -> bool {
        self.identity_busy() || self.identity_ui.exporting || self.live.as_ref().is_some_and(|live| {
            live.connect.busy || live.hosted.as_ref().is_some_and(|hosted| hosted.saving())
        })
    }

    pub fn show_account_setup(&mut self, step: AccountStep, cx: &mut Context<Self>) {
        if self.identity_busy() {
            return;
        }
        let previous = self.identity_ui.step;
        self.reset_identity_form();
        self.identity_ui.step = step;
        if step == AccountStep::Migrate {
            let Some(live) = self.live.as_ref().filter(|live| live.identity_ready()) else { return };
            let username = live.username().to_owned();
            let provider = if live.hosted.is_some() { "" } else { DEFAULT_PROVIDER };
            self.set_field(TextField::AccountProvider, provider);
            self.set_field(TextField::AccountUsername, username);
        } else if previous == AccountStep::Migrate {
            self.set_field(TextField::AccountProvider, DEFAULT_PROVIDER);
            self.form.remove(&TextField::AccountUsername);
        }
        self.open_modal(Modal::SignIn, cx);
    }

    pub fn cancel_account_migration(&mut self, cx: &mut Context<Self>) {
        if self.identity_busy() {
            return;
        }
        self.reset_identity_form();
        self.identity_ui.step = AccountStep::SignIn;
        self.set_field(TextField::AccountProvider, DEFAULT_PROVIDER);
        self.form.remove(&TextField::AccountUsername);
        self.close_modal(cx);
    }

    /// Continues with the saved local identity or opens setup on a fresh installation.
    pub fn continue_without_account(&mut self, cx: &mut Context<Self>) {
        if self.identity_busy() {
            return;
        }
        self.reset_identity_form();
        let Some(live) = self.live.as_mut() else { return self.close_modal(cx) };
        match live.store.identity() {
            Ok(Some(identity)) if super::valid_username(&live.profile.username) => {
                match live.store.select_identity(&IdentityMode::Local) {
                    Ok(()) => {
                        live.use_local(identity);
                        self.account_ready(true, cx);
                    }
                    Err(error) => self.identity_failed(error, cx),
                }
            }
            result => {
                if let Ok(Some(identity)) = result {
                    live.identity = Some(identity);
                }
                self.active_field = Some(TextField::DisplayName);
                self.open_modal(Modal::LocalIdentity, cx);
            }
        }
    }

    /// A stale local profile may contain a key but have no username yet.
    pub fn prompt_identity(&mut self, cx: &mut Context<Self>) {
        if self.live.as_ref().is_some_and(|live| live.identity.is_some()) {
            self.active_field = Some(TextField::DisplayName);
            self.open_modal(Modal::LocalIdentity, cx);
        } else {
            self.show_account_setup(AccountStep::SignIn, cx);
        }
    }

    pub fn choose_identity_backup(&mut self, cx: &mut Context<Self>) {
        self.pick_identity_file(|path| {
            let text = read_identity_backup(path)?;
            Ok(text.trim().to_owned())
        }, false, cx);
    }

    pub fn choose_link_image(&mut self, cx: &mut Context<Self>) {
        self.pick_identity_file(read_qr_image, true, cx);
    }

    fn pick_identity_file(
        &mut self,
        read: fn(&Path) -> Result<String, String>,
        link_image: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.begin_identity_action(cx) {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let result = match paths.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => {
                        let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
                        background(move || read(&path)).await.map(|text| Some((name, text)))
                    }
                    None => Ok(None),
                },
                Ok(Ok(None)) => Ok(None),
                _ => Err(t("native.state.identity.couldntOpenFilePicker").into()),
            };
            let _ = this.update(cx, |app, cx| {
                let Some(live) = app.live.as_mut() else { return };
                live.identity_busy = false;
                match result {
                    Ok(Some((_, text))) if link_image => {
                        app.set_field(TextField::DeviceLinkPayload, text);
                        app.active_field = Some(TextField::DeviceLinkCode);
                    }
                    Ok(Some((name, text))) => {
                        live.backup_name = name;
                        app.set_field(TextField::IdentityBackup, text);
                        app.active_field = Some(TextField::IdentityPassphrase);
                    }
                    Ok(None) => {}
                    Err(error) => live.identity_error = Some(error),
                }
                cx.notify();
            });
        }).detach();
    }

    pub fn submit_local_identity(&mut self, cx: &mut Context<Self>) {
        let username = self.field_text(TextField::DisplayName).trim().to_owned();
        let Some(live) = self.live.as_ref() else { return };
        if self.modal != Some(Modal::LocalIdentity) || live.identity_busy {
            return;
        }
        if !super::valid_username(&username) {
            return self.identity_failed(t("native.state.identity.chooseUsernameOf4To"), cx);
        }
        let backup = match self.backup_input() {
            Ok(backup) => backup,
            Err(error) => return self.identity_failed(error, cx),
        };
        let existing = live.identity.clone();
        self.begin_identity_action(cx);
        cx.spawn(async move |this, cx| {
            let result = background(move || prepare_identity(backup, existing)).await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(identity) => app.finish_local_identity(username, identity, None, cx),
                Err(error) => app.identity_failed(error, cx),
            });
        }).detach();
    }

    pub fn submit_hosted_account(&mut self, cx: &mut Context<Self>) {
        if self.modal != Some(Modal::SignIn) || self.identity_busy() {
            return;
        }
        let Some(live) = self.live.as_ref() else { return };
        let step = self.identity_ui.step;
        let provider = self.field_text(TextField::AccountProvider);
        let username = self.field_text(TextField::AccountUsername);
        let password = self.field_text(TextField::AccountPassword);
        let recovery_code = self.field_text(TextField::RecoveryCode);
        if step == AccountStep::Reset && password != self.field_text(TextField::AccountPasswordConfirmation) {
            return self.identity_failed(t("errors.passwordMismatch"), cx);
        }
        let backup = if step == AccountStep::Create {
            match self.backup_input() {
                Ok(backup) => backup,
                Err(error) => return self.identity_failed(error, cx),
            }
        } else {
            None
        };
        let account = live.hosted.as_ref().map(|hosted| hosted.account.clone());
        let identity = match step {
            AccountStep::Migrate => {
                if !live.identity_ready() || self.identity_actions_busy() {
                    return;
                }
                live.identity.clone()
            }
            AccountStep::Create if backup.is_none() => live.store.identity().ok().flatten(),
            _ => None,
        };
        let mut preferences = if step == AccountStep::Migrate && account.is_none() {
            live.local_preferences()
        } else {
            AccountPreferences::default()
        };
        preferences.appearance = Some(self.device_appearance.to_json());

        self.begin_identity_action(cx);
        cx.spawn(async move |this, cx| {
            let result = async move {
                let registration = match step {
                    AccountStep::Reset => return run(async move {
                        HostedAccount::reset_password(&provider, &username, &recovery_code, password).await
                    }).await.map_err(|error| error.to_string()),
                    AccountStep::Migrate => {
                        let identity = identity.ok_or(t("native.state.identity.localIdentityIsUnavailable"))?;
                        if let Some(account) = account {
                            return run(async move { account.transfer(&provider, &username, password, &identity).await })
                                .await.map_err(|error| error.to_string());
                        }
                        Some((identity, preferences))
                    }
                    AccountStep::Create => Some((background(move || prepare_identity(backup, identity)).await?, preferences)),
                    AccountStep::SignIn => None,
                };
                run(async move { HostedAccount::open(&provider, &username, password, registration).await })
                    .await.map_err(|error| error.to_string())
            }.await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(session) => app.finish_hosted_account(session, cx),
                Err(error) => app.identity_failed(error, cx),
            });
        }).detach();
    }

    fn finish_local_identity(
        &mut self,
        username: String,
        identity: Identity,
        linked: Option<AccountPreferences>,
        cx: &mut Context<Self>,
    ) {
        if !super::valid_username(&username) {
            return self.identity_failed(t("native.state.identity.chooseUsernameOf4To"), cx);
        }
        let Some(live) = self.live.as_mut() else { return };
        let result = (|| {
            if live.store.identity().ok().flatten().is_some_and(|existing| existing.public_key() != identity.public_key()) {
                return Err(t("errors.localIdentityExists").to_owned());
            }
            let mut profile = live.profile.clone();
            profile.username = username;
            if let Some(linked) = linked {
                for bookmark in linked.servers {
                    let server = live.saved_server(bookmark);
                    if let Some(saved) = profile.servers.iter_mut().find(|saved| saved.origin == server.origin) {
                        *saved = server;
                    } else {
                        profile.servers.push(server);
                    }
                }
                for password in linked.server_passwords.unwrap_or_default() {
                    live.store.save_bookmark_password(&password)?;
                }
            }
            live.store.save_identity(&identity)?;
            live.store.save_profile(&profile)?;
            live.store.select_identity(&IdentityMode::Local)?;
            live.profile = profile;
            live.use_local(identity);
            Ok(())
        })();
        match result {
            Ok(()) => self.account_ready(true, cx),
            Err(error) => self.identity_failed(error, cx),
        }
    }

    fn finish_hosted_account(&mut self, session: HostedSession, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut() else { return };
        let focus = live.servers.get(self.focused_server).map(|server| server.saved.origin.clone());
        let cache = match live.store.save_hosted(&session) {
            Ok(cache) => cache,
            Err(error) => return self.identity_failed(error, cx),
        };
        let changed = live.identity.as_ref().is_none_or(|identity| identity.public_key() != session.identity.public_key());
        live.use_hosted(cache, session);
        self.focused_server = focus.as_ref().and_then(|origin| live.index_of(origin)).unwrap_or(0);
        self.account_ready(changed, cx);
    }

    fn account_ready(&mut self, identity_changed: bool, cx: &mut Context<Self>) {
        self.reset_identity_form();
        self.identity_ui.step = AccountStep::SignIn;
        self.form.remove(&TextField::AccountUsername);
        self.set_field(TextField::AccountProvider, DEFAULT_PROVIDER);
        let live = self.live.as_mut().expect("live identity");
        live.identity_busy = false;
        let appearance = live.hosted.as_ref().and_then(|hosted| hosted.appearance()).unwrap_or_else(|| self.device_appearance.clone());
        self.apply_account_appearance(appearance, cx);
        self.close_modal(cx);
        if identity_changed {
            self.open_direct_archive();
        }
        self.restore_saved_servers(cx);
        cx.notify();
    }

    pub fn show_device_link_import(&mut self, cx: &mut Context<Self>) {
        if self.identity_busy() {
            return;
        }
        self.reset_identity_form();
        self.active_field = Some(TextField::DeviceLinkPayload);
        self.open_modal(Modal::DeviceLinkImport, cx);
    }

    pub fn submit_device_link(&mut self, cx: &mut Context<Self>) {
        if self.modal != Some(Modal::DeviceLinkImport) || !self.begin_identity_action(cx) {
            return;
        }
        let text = self.field_text(TextField::DeviceLinkPayload);
        let code = self.field_text(TextField::DeviceLinkCode);
        cx.spawn(async move |this, cx| {
            let result = background(move || device_link::open(&text, &code).map_err(|error| error.to_string())).await;
            match result {
                Ok(LinkedIdentity::Hosted(account)) => {
                    let result = run(async move { account.sign_in().await }).await;
                    let _ = this.update(cx, |app, cx| match result {
                        Ok(session) => app.finish_hosted_account(session, cx),
                        Err(error) => app.identity_failed(error.to_string(), cx),
                    });
                }
                Ok(LinkedIdentity::Local { identity, username, preferences }) => {
                    let _ = this.update(cx, |app, cx| app.finish_local_identity(username, identity, Some(preferences), cx));
                }
                Err(error) => {
                    let _ = this.update(cx, |app, cx| app.identity_failed(error, cx));
                }
            }
        }).detach();
    }

    pub fn show_device_link(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_ref() else { return };
        let Some(identity) = live.identity.clone() else { return };
        let hosted = live.hosted.as_ref().map(|hosted| hosted.account.clone());
        let local = hosted.is_none().then(|| (live.username().to_owned(), live.local_preferences()));
        if !self.begin_identity_action(cx) {
            return;
        }
        self.open_modal(Modal::DeviceLinkExport, cx);
        cx.spawn(async move |this, cx| {
            let result = background(move || {
                let link = match (hosted, local) {
                    (Some(account), _) => DeviceLink::hosted(account),
                    (_, Some((username, preferences))) => DeviceLink::local(username, &identity, preferences),
                    _ => unreachable!("an active identity is local or hosted"),
                }.map_err(|error| error.to_string())?;
                let image = render_qr(&link.payload)?;
                Ok(LinkPreview { link, image })
            }).await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(link) => {
                    app.identity_ui.link = Some(link);
                    app.live.as_mut().unwrap().identity_busy = false;
                    cx.notify();
                }
                Err(error) => app.identity_failed(error, cx),
            });
        }).detach();
    }

    pub fn create_recovery_code(&mut self, cx: &mut Context<Self>) {
        let Some(account) = self.live.as_ref().and_then(|live| live.hosted.as_ref()).map(|hosted| hosted.account.clone()) else { return };
        if self.modal != Some(Modal::RecoveryCode) || !self.begin_identity_action(cx) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = run(async move { account.create_recovery_code().await }).await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(code) => {
                    app.identity_ui.recovery_code = Some(code);
                    app.live.as_mut().unwrap().identity_busy = false;
                    cx.notify();
                }
                Err(error) => app.identity_failed(error.to_string(), cx),
            });
        }).detach();
    }

    pub fn copy_identity_text(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.identity_ui.copied = true;
        cx.notify();
    }

    pub fn reset_identity_form(&mut self) {
        for field in [
            TextField::AccountPassword, TextField::AccountPasswordConfirmation, TextField::RecoveryCode,
            TextField::IdentityBackup, TextField::IdentityPassphrase, TextField::DisplayName,
            TextField::DeviceLinkPayload, TextField::DeviceLinkCode,
        ] {
            self.form.remove(&field);
            self.revealed.remove(&field);
        }
        self.active_field = None;
        self.selected_all = None;
        self.checks.remove("identity.useBackup");
        self.identity_ui.recovery_code = None;
        self.identity_ui.link = None;
        self.identity_ui.copied = false;
        if let Some(live) = self.live.as_mut() {
            live.backup_name = None;
            live.identity_error = None;
        }
    }

    fn backup_input(&self) -> Result<Option<(String, String)>, &'static str> {
        if !self.checks.contains("identity.useBackup") {
            return Ok(None);
        }
        let text = self.field_text(TextField::IdentityBackup);
        if text.is_empty() {
            return Err(t("identity.local.chooseBackup"));
        }
        let passphrase = self.field_text(TextField::IdentityPassphrase);
        if passphrase.chars().count() < MIN_PASSPHRASE {
            return Err(t("native.state.identity.backupPassphraseHasAtLeast"));
        }
        Ok(Some((text, passphrase)))
    }

    fn begin_identity_action(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(live) = self.live.as_mut().filter(|live| !live.identity_busy) else { return false };
        live.identity_busy = true;
        live.identity_error = None;
        self.active_field = None;
        cx.notify();
        true
    }

    fn identity_failed(&mut self, error: impl Into<String>, cx: &mut Context<Self>) {
        if let Some(live) = self.live.as_mut() {
            live.identity_busy = false;
            live.identity_error = Some(error.into());
            cx.notify();
        }
    }

    pub fn export_identity(&mut self, cx: &mut Context<Self>) {
        let passphrase = self.field_text(TextField::ExportPassphrase);
        let Some(identity) = self.live.as_ref().and_then(|live| live.identity.clone()) else { return };
        if self.identity_actions_busy() || passphrase.chars().count() < MIN_PASSPHRASE {
            return;
        }
        self.identity_ui.exporting = true;
        self.identity_ui.export_status = None;
        self.identity_ui.export_error = None;
        self.active_field = None;
        let directory = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from).unwrap_or_default();
        let path = cx.prompt_for_new_path(&directory, Some("korero.identity"));
        cx.spawn(async move |this, cx| {
            let result = match path.await {
                Ok(Ok(Some(path))) => background(move || {
                    let blob = identity.export(&passphrase).map_err(|error| error.to_string())?;
                    write_private(&path, &blob).map_err(|error| t_with("native.state.identity.couldntSaveBackup", &[("error", &error)]))?;
                    Ok(Some(t_with("native.state.identity.savedYourEncryptedIdentityTo", &[("path", &path.display())])))
                }).await,
                Ok(Ok(None)) => Ok(None),
                _ => Err(t("native.state.identity.couldntOpenSaveDialog").into()),
            };
            let _ = this.update(cx, |app, cx| {
                app.identity_ui.exporting = false;
                match result {
                    Ok(Some(status)) => {
                        app.form.remove(&TextField::ExportPassphrase);
                        app.revealed.remove(&TextField::ExportPassphrase);
                        app.identity_ui.export_status = Some(status);
                    }
                    Ok(None) => {}
                    Err(error) => app.identity_ui.export_error = Some(error),
                }
                cx.notify();
            });
        }).detach();
    }

    /// Drops the provider sign-in and cached account data, while a local identity remains
    /// available through Continue without an account.
    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        if self.identity_actions_busy() {
            return;
        }
        let Some(live) = self.live.as_mut() else { return self.close_modal(cx) };
        let hosted = live.hosted.is_some();
        if let Err(error) = live.store.select_identity(&IdentityMode::SignedOut) {
            self.identity_ui.sign_out_error = Some(error);
            cx.notify();
            return;
        }
        live.identity_busy = true;
        for server in &live.servers {
            live.forget_server_session(&server.saved.origin);
        }
        self.voice_channel = None;
        self.set_talking(false, cx);
        #[cfg(feature = "screen-share")]
        self.clear_screens(cx);
        let closing = self.close_all_sessions();
        if hosted {
            self.forget_direct_archive();
        }
        let live = self.live.as_mut().expect("live identity");
        live.servers.clear();
        live.hosted = None;
        live.identity = None;
        live.account = Default::default();
        live.connect = Default::default();
        live.notice = None;
        self.focused_server = 0;
        self.dismiss_all_pokes();
        self.open_direct_archive();
        self.forget_chat();
        self.apply_account_appearance(self.device_appearance.clone(), cx);
        self.show_room(RoomView::Chat, cx);
        self.go(Route::Workspace, cx);
        self.sync_channels();
        self.form.remove(&TextField::ExportPassphrase);
        self.revealed.remove(&TextField::ExportPassphrase);
        cx.spawn(async move |this, cx| {
            closing.await;
            let _ = this.update(cx, |app, cx| {
                app.identity_ui = Default::default();
                app.live.as_mut().unwrap().identity_busy = false;
                app.show_account_setup(AccountStep::SignIn, cx);
            });
        }).detach();
    }
}

async fn background<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    runtime().spawn_blocking(work).await.map_err(|error| error.to_string())?
}

fn read_identity_backup(path: &Path) -> Result<String, String> {
    let invalid = || t("errors.invalidBackup").to_owned();
    if std::fs::metadata(path).map_err(|_| invalid())?.len() > 1024 {
        return Err(invalid());
    }
    std::fs::read_to_string(path).map_err(|_| invalid())
}

fn prepare_identity(backup: Option<(String, String)>, existing: Option<Identity>) -> Result<Identity, String> {
    if let Some((text, passphrase)) = backup {
        return Identity::import(&text, &passphrase).map_err(|error| error.to_string());
    }
    Ok(existing.unwrap_or_else(Identity::generate))
}

fn render_qr(payload: &str) -> Result<Arc<RenderImage>, String> {
    let qr = QrCode::encode_binary(payload.as_bytes(), QrCodeEcc::Low).map_err(|_| t("native.state.identity.couldntDrawLinkQrCode"))?;
    let size = qr.size() as u32;
    let quiet_zone = 4;
    let scale = (352 / (size + 2 * quiet_zone)).max(2);
    let width = (size + 2 * quiet_zone) * scale;
    let pixels = image::RgbaImage::from_fn(width, width, |x, y| {
        let x = (x / scale) as i32 - quiet_zone as i32;
        let y = (y / scale) as i32 - quiet_zone as i32;
        if qr.get_module(x, y) { image::Rgba([0, 0, 0, 255]) } else { image::Rgba([255, 255, 255, 255]) }
    });
    Ok(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

fn read_qr_image(path: &Path) -> Result<String, String> {
    let unreadable = || t("native.state.identity.couldntReadThatQrCode").to_owned();
    if std::fs::metadata(path).map_err(|_| unreadable())?.len() > 16 * 1024 * 1024 {
        return Err(unreadable());
    }
    let mut reader = image::ImageReader::open(path).and_then(|file| file.with_guessed_format()).map_err(|_| unreadable())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| unreadable())?.into_luma8();
    let mut scanner = quircs::Quirc::default();
    scanner.identify(image.width() as usize, image.height() as usize, image.as_raw())
        .filter_map(|code| code.ok()?.decode().ok())
        .filter_map(|code| String::from_utf8(code.payload).ok())
        .find(|code| code.starts_with(device_link::PREFIX) && code.len() <= device_link::MAX_PAYLOAD_LENGTH)
        .ok_or_else(|| t("native.state.identity.imageDoesntContainKoreroChat").into())
}
