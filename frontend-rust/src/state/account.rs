//! The Account settings page in live mode (`routes/settings/+page.svelte` and
//! `ServerSessions.svelte`): the focused server's display name and the account's sessions there.

use crate::i18n::t;
use gpui::{AppContext, Context, MouseButton, MouseMoveEvent, Pixels, Point};
use korero_client::{AccountSession, Origin};

use super::{picture::{self, PictureCrop}, runtime::run};
use crate::app::{KoreroApp, Modal, Route, SettingsPage, SliderKind, TextField};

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
    pub picture_picking: bool,
    pub picture_busy: bool,
    pub picture_crop: Option<PictureCrop>,
    picture_drag: Option<(Point<Pixels>, Pixels)>,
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

    fn focused_account_key(&self) -> Option<(Origin, String)> {
        Some((self.focused_live()?.saved.origin.clone(), self.focused_snapshot()?.connection_id.clone()))
    }

    /// Keeps the page in step with the focused connection: called while the page renders.
    pub fn sync_account_page(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_ref() else { return };
        let snapshot = self.focused_snapshot();
        let key = self.focused_account_key();
        let name = snapshot.map(|s| s.account.display_name.clone()).unwrap_or_default();
        let editing = self.active_field == Some(TextField::ProfileName);
        if live.account.key != key {
            if self.modal == Some(Modal::CropPicture) {
                self.close_modal(cx);
            }
            self.live.as_mut().unwrap().account = AccountPage { key: key.clone(), shown_name: name.clone(), ..AccountPage::default() };
            self.form.insert(TextField::ProfileName, name);
            if key.is_some() {
                self.load_sessions(cx);
                self.load_picture(cx);
            }
        } else if live.account.shown_name != name && !editing {
            self.live.as_mut().unwrap().account.shown_name = name.clone();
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
            let image = result.ok().flatten().and_then(|png| picture::decode(&png).ok());
            let _ = this.update(cx, |app, cx| {
                let Some(page) = app.account_page_mut().filter(|page| page.key == key) else { return };
                if page.picture_loaded.as_ref() == Some(&revision) {
                    page.picture = image;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Opens the crop editor after the file is selected and decoded.
    pub fn replace_picture(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.focused_account_key() else { return };
        let Some(page) = self.account_page_mut() else { return };
        if page.key.as_ref() != Some(&key) || page.picture_busy || page.picture_picking {
            return;
        }
        page.picture_picking = true;
        page.picture_error = None;
        page.picture_status = None;
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(t("native.state.account.choosePicture").into()) });
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let result = match paths.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => executor.spawn(async move { PictureCrop::open(&path).map(Some) }).await,
                    None => Ok(None),
                },
                Ok(Err(error)) => Err(error.to_string()),
                _ => Ok(None),
            };
            let _ = this.update(cx, |app, cx| {
                let active = app.route == Route::Settings(SettingsPage::Account)
                    && app.modal.is_none() && app.focused_account_key().as_ref() == Some(&key);
                let Some(page) = app.account_page_mut().filter(|page| page.key.as_ref() == Some(&key)) else { return };
                page.picture_picking = false;
                if active {
                    match result {
                        Ok(Some(crop)) => {
                            page.picture_crop = Some(crop);
                            app.open_modal(Modal::CropPicture, cx);
                        }
                        Ok(None) => {}
                        Err(error) => page.picture_error = Some(error),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn picture_zoom(&self) -> u32 {
        self.live.as_ref().and_then(|live| live.account.picture_crop.as_ref()).map_or(100, PictureCrop::zoom)
    }

    pub fn set_picture_zoom(&mut self, value: u32) {
        if let Some(crop) = self.editable_picture_crop() {
            crop.set_zoom(value);
        }
    }

    fn editable_picture_crop(&mut self) -> Option<&mut PictureCrop> {
        self.account_page_mut().filter(|page| !page.picture_busy)?.picture_crop.as_mut()
    }

    pub fn reset_picture_crop(&mut self, cx: &mut Context<Self>) {
        if let Some(crop) = self.editable_picture_crop() {
            crop.reset();
            cx.notify();
        }
    }

    pub fn start_picture_drag(&mut self, position: Point<Pixels>, width: Pixels) {
        if let Some(page) = self.account_page_mut().filter(|page| page.picture_crop.is_some() && !page.picture_busy) {
            page.picture_drag = Some((position, width));
        }
    }

    pub fn drag_picture(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(page) = self.account_page_mut() else { return };
        let Some((previous, width)) = page.picture_drag.take() else { return };
        if event.pressed_button == Some(MouseButton::Left) && width > gpui::px(0.) {
            page.picture_drag = Some((event.position, width));
            if let Some(crop) = self.editable_picture_crop() {
                let delta = event.position - previous;
                crop.pan(delta.x / width, delta.y / width);
                cx.notify();
            }
        }
    }

    pub fn finish_picture_drag(&mut self) {
        if let Some(page) = self.account_page_mut() {
            page.picture_drag = None;
        }
    }

    pub fn discard_picture_crop(&mut self, cx: &mut Context<Self>) {
        self.finish_picture_drag();
        if self.dragging == Some(SliderKind::PictureZoom) {
            self.dragging = None;
        }
        if let Some(crop) = self.account_page_mut().and_then(|page| page.picture_crop.take()) {
            cx.drop_image(crop.preview, None);
        }
    }

    pub fn save_picture_crop(&mut self, cx: &mut Context<Self>) {
        if let Some(crop) = self.editable_picture_crop().cloned() {
            self.upload_picture(Some(crop), cx);
        }
    }

    pub fn remove_picture(&mut self, cx: &mut Context<Self>) {
        self.upload_picture(None, cx);
    }

    fn upload_picture(&mut self, crop: Option<PictureCrop>, cx: &mut Context<Self>) {
        let Some(key) = self.focused_account_key() else { return };
        let Some(session) = self.focused_live().and_then(|s| s.session.clone()) else { return };
        let Some(page) = self.account_page_mut() else { return };
        if page.key.as_ref() != Some(&key) || page.picture_busy || page.picture_picking {
            return;
        }
        page.picture_busy = true;
        page.picture_status = None;
        page.picture_error = None;
        let removing = crop.is_none();
        let encode = cx.background_spawn(async move { crop.map(|crop| crop.encode()).transpose() });
        cx.spawn(async move |this, cx| {
            let result = match encode.await {
                Ok(png) => {
                    let preview = png.as_deref().and_then(|png| picture::decode(png).ok());
                    run(async move {
                        let token = session.tokens().access_token().await?;
                        session.http().update_picture(&token, png.as_deref()).await
                    })
                    .await.map(|revision| (revision, preview)).map_err(|error| error.to_string())
                }
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |app, cx| {
                let Some(page) = app.account_page_mut().filter(|page| page.key.as_ref() == Some(&key)) else { return };
                page.picture_busy = false;
                match result {
                    Ok((revision, preview)) => {
                        page.picture = preview;
                        page.picture_loaded = Some(revision);
                        page.picture_status = Some(if removing { t("native.state.account.profilePictureRemoved") } else { t("native.state.account.profilePictureUpdated") }.into());
                        if !removing && app.modal == Some(Modal::CropPicture) {
                            app.close_modal(cx);
                        }
                    }
                    Err(error) => page.picture_error = Some(error),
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
                        page.status = Some(t("native.state.account.displayNameUpdated").into());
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
