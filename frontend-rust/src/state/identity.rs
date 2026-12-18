//! The Account page's identity cards: the encrypted backup export and signing out of this
//! device. Hosted accounts (recovery codes, provider transfers, phone linking) need the account
//! provider API, which the native client doesn't speak yet.

use gpui::Context;

use super::runtime::runtime;
use crate::app::{KoreroApp, Modal, TextField};

/// The shortest passphrase an export accepts, as in the web client.
pub const MIN_PASSPHRASE: usize = 12;

#[derive(Default)]
pub struct IdentityUi {
    pub exporting: bool,
    pub export_status: Option<String>,
    pub export_error: Option<String>,
    /// Why a hosted-account action isn't available.
    pub notice: Option<String>,
    pub signing_out: bool,
}

impl KoreroApp {
    /// "Export identity": encrypts the private key with the passphrase and saves it where the
    /// user chooses. The 600,000-round key derivation runs off the UI thread.
    pub fn export_identity(&mut self, cx: &mut Context<Self>) {
        let passphrase = self.field_text(TextField::ExportPassphrase);
        let Some(identity) = self.live.as_ref().and_then(|live| live.identity.clone()) else { return };
        if self.identity_ui.exporting || passphrase.chars().count() < MIN_PASSPHRASE {
            return;
        }
        self.identity_ui.exporting = true;
        self.identity_ui.export_status = None;
        self.identity_ui.export_error = None;
        self.active_field = None;
        let username = self.live.as_ref().map(|live| live.profile.username.clone()).unwrap_or_default();
        let name = if username.is_empty() { "korero.identity".to_owned() } else { format!("{username}.identity") };
        let directory = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
        let path = cx.prompt_for_new_path(&directory, Some(&name));
        cx.spawn(async move |this, cx| {
            let chosen = match path.await {
                Ok(Ok(Some(path))) => path,
                _ => {
                    let _ = this.update(cx, |app, cx| {
                        app.identity_ui.exporting = false;
                        cx.notify();
                    });
                    return;
                }
            };
            let target = chosen.clone();
            let result = runtime()
                .spawn_blocking(move || -> Result<(), String> {
                    let blob = identity.export(&passphrase).map_err(|error| error.to_string())?;
                    std::fs::write(&target, blob).map_err(|error| format!("Couldn’t save the backup: {error}"))
                })
                .await
                .unwrap_or_else(|error| Err(error.to_string()));
            let _ = this.update(cx, |app, cx| {
                app.identity_ui.exporting = false;
                match result {
                    Ok(()) => {
                        app.form.remove(&TextField::ExportPassphrase);
                        app.identity_ui.export_status = Some(format!("Saved your encrypted identity to {}.", chosen.display()));
                    }
                    Err(error) => app.identity_ui.export_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn hosted_account_notice(&mut self, message: &str, cx: &mut Context<Self>) {
        self.identity_ui.notice = Some(message.to_owned());
        cx.notify();
    }

    /// Signs out of this device: closes every session, forgets the identity and each server's
    /// device credentials, and returns to sign-in. Saved servers stay in the list.
    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        if self.live.is_none() {
            return self.close_modal(cx);
        }
        self.identity_ui.signing_out = true;
        self.voice_channel = None;
        self.set_talking(false, cx);
        let closing = self.close_all_sessions();
        self.forget_direct_archive();
        let live = self.live.as_mut().unwrap();
        for server in &live.servers {
            live.store.forget_session(&server.saved.origin);
        }
        live.store.forget_identity();
        live.identity = None;
        for server in &mut live.servers {
            server.view = None;
            server.events = None;
            server.voice_status = None;
            server.error = None;
        }
        live.account = Default::default();
        cx.spawn(async move |this, cx| {
            closing.await;
            let _ = this.update(cx, |app, cx| {
                app.identity_ui = Default::default();
                app.sync_channels();
                app.modal = Some(Modal::SignIn);
                cx.notify();
            });
        })
        .detach();
        self.show_room(crate::app::RoomView::Chat, cx);
        self.go(crate::app::Route::Workspace, cx);
        self.forget_chat();
    }
}
