//! The Account settings page in live mode (`routes/settings/+page.svelte` and
//! `ServerSessions.svelte`): the focused server's display name and the account's sessions there.

use gpui::Context;
use korero_client::{AccountSession, Origin};

use super::runtime::run;
use crate::app::{KoreroApp, Modal, TextField};

/// What the Account page shows for the focused server. It resets when the server or the
/// connection changes, as the web page does with `{#key connectionId}`.
#[derive(Default)]
pub struct AccountPage {
    /// The (server, connection) the page belongs to.
    key: Option<(Origin, String)>,
    /// The display name last copied into the field, so a rename from elsewhere shows up unless
    /// the user is editing.
    shown_name: String,
    pub sessions: Vec<AccountSession>,
    pub loading: bool,
    pub load_error: Option<String>,
    pub saving: bool,
    pub status: Option<String>,
    pub error: Option<String>,
    /// The session the revoke dialog asks about.
    pub revoke: Option<AccountSession>,
    pub revoking: bool,
    pub revoke_error: Option<String>,
    pub revoked: bool,
    /// The profile picture shown, and the revision it was loaded for (`None` for no picture).
    pub picture: Option<std::sync::Arc<gpui::RenderImage>>,
    pub picture_loaded: Option<Option<String>>,
    pub picture_busy: bool,
    pub picture_status: Option<String>,
    pub picture_error: Option<String>,
}

/// `dateStyle: "medium", timeStyle: "medium"` in the local time zone.
pub fn format_time(ms: i64) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_millis_opt(ms).single() {
        Some(time) => time.format("%-d %b %Y, %-I:%M:%S %P").to_string(),
        None => String::new(),
    }
}

impl KoreroApp {
    fn account_page_mut(&mut self) -> Option<&mut AccountPage> {
        self.live.as_mut().map(|live| &mut live.account)
    }

    /// Keeps the page in step with the focused connection: called while the page renders.
    pub fn sync_account_page(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_ref() else { return };
        let origin = live.servers.get(self.focused_server).map(|s| s.saved.origin.clone());
        let snapshot = self.focused_snapshot();
        let key = origin.zip(snapshot.map(|s| s.connection_id.clone()));
        let name = snapshot.map(|s| s.account.display_name.clone()).unwrap_or_default();
        let editing = self.active_field == Some(TextField::ProfileName);
        let page = &mut self.live.as_mut().unwrap().account;
        if page.key != key {
            *page = AccountPage { key: key.clone(), ..AccountPage::default() };
            page.shown_name = name.clone();
            self.form.insert(TextField::ProfileName, name);
            if key.is_some() {
                self.load_sessions(cx);
                self.load_picture(cx);
            }
        } else if page.shown_name != name && !editing {
            page.shown_name = name.clone();
            self.form.insert(TextField::ProfileName, name);
        }
        // A new picture revision, from here or another device.
        let avatar = self.focused_snapshot().map(|s| s.account.avatar_id.clone());
        let page = &self.live.as_ref().unwrap().account;
        if page.key.is_some() && !page.picture_busy && avatar.is_some() && page.picture_loaded != avatar {
            self.load_picture(cx);
        }
    }

    /// Fetches the account's profile picture on the focused server.
    pub fn load_picture(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.focused_snapshot() else { return };
        let revision = snapshot.account.avatar_id.clone();
        let account = snapshot.account.id.clone();
        let Some(session) = self.focused_live().and_then(|s| s.session.clone()) else { return };
        let Some(page) = self.account_page_mut() else { return };
        page.picture_loaded = Some(revision.clone());
        if revision.is_none() {
            page.picture = None;
            return;
        }
        let key = page.key.clone();
        cx.spawn(async move |this, cx| {
            let result = run(async move {
                let token = session.tokens().access_token().await?;
                session.http().picture(&token, &account).await
            })
            .await;
            let image = result.ok().flatten().and_then(|png| crate::state::picture::decode(&png).ok());
            let _ = this.update(cx, |app, cx| {
                let Some(page) = app.account_page_mut().filter(|page| page.key == key) else { return };
                page.picture = image;
                cx.notify();
            });
        })
        .detach();
    }

    /// "Replace": picks an image, crops it to a centred square, scales it to the server's limit
    /// and uploads it as PNG.
    pub fn replace_picture(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose picture".into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |app, cx| {
                let prepared = crate::state::picture::prepare(&path);
                match prepared {
                    Ok(png) => app.upload_picture(Some(png), cx),
                    Err(error) => {
                        if let Some(page) = app.account_page_mut() {
                            page.picture_error = Some(error);
                            page.picture_status = None;
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Uploads a prepared PNG, or removes the picture with `None`.
    pub fn upload_picture(&mut self, png: Option<Vec<u8>>, cx: &mut Context<Self>) {
        let Some(session) = self.focused_live().and_then(|s| s.session.clone()) else { return };
        let Some(page) = self.account_page_mut() else { return };
        if page.picture_busy {
            return;
        }
        page.picture_busy = true;
        page.picture_status = None;
        page.picture_error = None;
        let key = page.key.clone();
        let removing = png.is_none();
        let preview = png.as_deref().and_then(|png| crate::state::picture::decode(png).ok());
        cx.spawn(async move |this, cx| {
            let result = run(async move {
                let token = session.tokens().access_token().await?;
                session.http().update_picture(&token, png.as_deref()).await
            })
            .await;
            let _ = this.update(cx, |app, cx| {
                let Some(page) = app.account_page_mut().filter(|page| page.key == key) else { return };
                page.picture_busy = false;
                match result {
                    Ok(revision) => {
                        page.picture = preview;
                        page.picture_loaded = Some(revision);
                        page.picture_status = Some(if removing { "Profile picture removed." } else { "Profile picture updated." }.into());
                    }
                    Err(error) => page.picture_error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Lists the account's sessions on the focused server, current first, then most recent.
    pub fn load_sessions(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.focused_live().and_then(|s| s.session.clone()) else { return };
        let Some(page) = self.account_page_mut() else { return };
        if page.loading {
            return;
        }
        page.loading = true;
        page.load_error = None;
        page.revoked = false;
        let key = page.key.clone();
        cx.spawn(async move |this, cx| {
            let result = run(async move {
                let token = session.tokens().access_token().await?;
                session.http().sessions(&token).await
            })
            .await;
            let _ = this.update(cx, |app, cx| {
                let Some(page) = app.account_page_mut().filter(|page| page.key == key) else { return };
                page.loading = false;
                match result {
                    Ok(mut sessions) => {
                        sessions.sort_by(|a, b| b.current.cmp(&a.current).then(b.last_active.cmp(&a.last_active)));
                        page.sessions = sessions;
                    }
                    Err(error) => page.load_error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// "Save name": renames the account on the focused server. The new name arrives with the
    /// next snapshot.
    pub fn save_display_name(&mut self, cx: &mut Context<Self>) {
        let name = self.field_text(TextField::ProfileName).trim().to_owned();
        let Some(session) = self.focused_live().and_then(|s| s.session.clone()) else { return };
        let Some(page) = self.account_page_mut() else { return };
        if page.saving || name.is_empty() {
            return;
        }
        page.saving = true;
        page.status = None;
        page.error = None;
        let key = page.key.clone();
        self.active_field = None;
        cx.spawn(async move |this, cx| {
            let result = run(async move {
                let token = session.tokens().access_token().await?;
                session.http().update_account(&token, &name).await
            })
            .await;
            let _ = this.update(cx, |app, cx| {
                let Some(page) = app.account_page_mut().filter(|page| page.key == key) else { return };
                page.saving = false;
                match result {
                    Ok(account) => {
                        page.status = Some("Display name updated.".into());
                        page.shown_name = account.display_name.clone();
                        app.form.insert(TextField::ProfileName, account.display_name);
                    }
                    Err(error) => page.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Opens or closes the revoke confirmation for a session.
    pub fn choose_revoke(&mut self, session: Option<AccountSession>, cx: &mut Context<Self>) {
        let Some(page) = self.account_page_mut() else { return };
        let open = session.is_some();
        page.revoke = session;
        page.revoked = false;
        page.revoke_error = None;
        if open {
            self.open_modal(Modal::RevokeSession, cx);
        } else {
            self.close_modal(cx);
        }
    }

    pub fn revoke_session(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.focused_live().and_then(|s| s.session.clone()) else { return };
        let Some(page) = self.account_page_mut() else { return };
        let Some(target) = page.revoke.clone() else { return };
        if page.revoking {
            return;
        }
        page.revoking = true;
        page.revoke_error = None;
        let key = page.key.clone();
        cx.spawn(async move |this, cx| {
            let id = target.id.clone();
            let result = run(async move {
                let token = session.tokens().access_token().await?;
                session.http().revoke_session(&token, &id).await
            })
            .await;
            let _ = this.update(cx, |app, cx| {
                let Some(page) = app.account_page_mut().filter(|page| page.key == key) else { return };
                page.revoking = false;
                match result {
                    Ok(()) => {
                        page.sessions.retain(|s| s.id != target.id);
                        page.revoke = None;
                        page.revoked = true;
                        if app.modal == Some(Modal::RevokeSession) {
                            app.modal = None;
                        }
                    }
                    Err(error) => page.revoke_error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
