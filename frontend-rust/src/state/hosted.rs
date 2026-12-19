//! Keeps the active provider profile and serializes edits to its bookmarks and appearance.

use crate::i18n::t_with;
use std::sync::Arc;

use gpui::Context;
use korero_client::hosted::{AccountPreferences, Bookmark, BookmarkPassword, HostedAccount};
use korero_client::Origin;
use uuid::Uuid;

use crate::app::{KoreroApp, Modal, Status};
use crate::appearance::{parse_appearance, Appearance};

use super::runtime::run;

type AppearanceEdit = Arc<dyn Fn(&mut Appearance) + Send + Sync>;

#[derive(Clone)]
pub enum ProfileEdit {
    SaveServer(Bookmark, Option<BookmarkPassword>),
    RemoveServer(Origin),
    AutoConnect(Origin, bool),
    ForgetPassword(BookmarkPassword),
    Appearance { edit: AppearanceEdit, fallback: Appearance },
}

impl ProfileEdit {
    fn apply(&self, preferences: &mut AccountPreferences) {
        match self {
            Self::SaveServer(bookmark, password) => {
                if let Some(existing) = preferences.servers.iter_mut().find(|server| server.origin == bookmark.origin) {
                    existing.name.clone_from(&bookmark.name);
                    existing.password_required = bookmark.password_required;
                } else {
                    preferences.servers.push(bookmark.clone());
                }
                if let Some(password) = password {
                    let entries = preferences.server_passwords.get_or_insert_with(Vec::new);
                    entries.retain(|entry| entry.origin != password.origin);
                    entries.push(password.clone());
                }
            }
            Self::RemoveServer(origin) => {
                preferences.servers.retain(|server| &server.origin != origin);
                if let Some(entries) = &mut preferences.server_passwords {
                    entries.retain(|entry| &entry.origin != origin);
                }
            }
            Self::AutoConnect(origin, enabled) => {
                if let Some(server) = preferences.servers.iter_mut().find(|server| &server.origin == origin) {
                    server.auto_connect = *enabled;
                }
            }
            Self::ForgetPassword(rejected) => {
                if let Some(entries) = &mut preferences.server_passwords {
                    entries.retain(|entry| entry != rejected);
                }
            }
            Self::Appearance { edit, fallback } => {
                let mut appearance = preferences.appearance.as_ref().and_then(parse_appearance).unwrap_or_else(|| fallback.clone());
                edit(&mut appearance);
                preferences.appearance = Some(appearance.to_json());
            }
        }
    }
}

pub struct HostedProfile {
    pub cache: Uuid,
    pub account: HostedAccount,
    preferences: AccountPreferences,
    /// The prefix of this list submitted to the provider stays here until the request completes.
    pending: Vec<ProfileEdit>,
    syncing: bool,
    pub error: Option<String>,
}

impl HostedProfile {
    pub fn new(cache: Uuid, account: HostedAccount, preferences: AccountPreferences) -> Self {
        Self { cache, account, preferences, pending: Vec::new(), syncing: false, error: None }
    }

    fn projected(&self) -> AccountPreferences {
        let mut preferences = self.preferences.clone();
        for edit in &self.pending {
            edit.apply(&mut preferences);
        }
        preferences
    }

    pub fn passwords(&self, origin: &Origin) -> Vec<BookmarkPassword> {
        self.projected().server_passwords.unwrap_or_default().into_iter().filter(|entry| &entry.origin == origin).collect()
    }

    pub fn appearance(&self) -> Option<Appearance> {
        self.projected().appearance.as_ref().and_then(parse_appearance)
    }

    pub fn saving(&self) -> bool { !self.pending.is_empty() }

    pub fn removing(&self, origin: &Origin) -> bool {
        self.pending.iter().any(|edit| matches!(edit, ProfileEdit::RemoveServer(target) if target == origin))
    }
}

impl KoreroApp {
    pub fn edit_hosted_profile(&mut self, edit: ProfileEdit, cx: &mut Context<Self>) {
        if let Some(hosted) = self.live.as_mut().and_then(|live| live.hosted.as_mut()) {
            hosted.pending.push(edit);
            self.sync_hosted_profile(cx);
        }
    }

    pub fn sync_hosted_profile(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut().filter(|live| !live.identity_busy) else { return };
        let (Some(hosted), Some(identity)) = (live.hosted.as_mut(), live.identity.clone()) else { return };
        if hosted.syncing {
            return;
        }
        hosted.syncing = true;
        let cache = hosted.cache;
        let account = hosted.account.clone();
        let edits = hosted.pending.clone();
        let count = edits.len();
        let appearance_changed = edits.iter().any(|edit| matches!(edit, ProfileEdit::Appearance { .. }));
        let removed: Vec<_> = edits.iter().filter_map(|edit| match edit {
            ProfileEdit::RemoveServer(origin) => Some(origin.clone()),
            _ => None,
        }).collect();
        cx.spawn(async move |this, cx| {
            let result = run(async move {
                account.update_preferences(&identity, |preferences| {
                    for edit in &edits {
                        edit.apply(preferences);
                    }
                }).await
            }).await;
            let _ = this.update(cx, |app, cx| {
                let Some(live) = app.live.as_mut() else { return };
                let Some(hosted) = live.hosted.as_mut().filter(|hosted| hosted.cache == cache) else { return };
                hosted.syncing = false;
                hosted.pending.drain(..count);
                let updated = result.is_ok();
                match result {
                    Ok((envelope, preferences)) => {
                        hosted.error = live.store.cache_hosted(cache, &envelope).err()
                            .map(|error| t_with("native.state.hosted.couldntCacheHostedAccountSettings", &[("error", &error)]));
                        hosted.preferences = preferences;
                    }
                    Err(error) if count > 0 => {
                        let message = t_with("native.state.hosted.couldntSyncAccountSettings", &[("error", &error)]);
                        if appearance_changed {
                            app.appearance_status = Some(Status::Error(message.clone()));
                        }
                        live.notice = Some(message.clone());
                        hosted.error = Some(message);
                    }
                    Err(_) if !hosted.saving() => return, // The cached profile works offline.
                    Err(_) => {}
                }
                let preferences = hosted.projected();
                let more = hosted.saving();
                if updated {
                    for origin in removed {
                        if !preferences.servers.iter().any(|bookmark| bookmark.origin == origin) {
                            app.forget_server_data(&origin, cx);
                        }
                    }
                }
                app.apply_hosted_bookmarks(&preferences.servers, cx);
                let appearance = preferences.appearance.as_ref().and_then(parse_appearance).unwrap_or_else(|| app.device_appearance.clone());
                app.apply_account_appearance(appearance, cx);
                if more {
                    app.sync_hosted_profile(cx);
                }
                cx.notify();
            });
        }).detach();
    }

    pub fn removing_hosted_bookmark(&self, index: usize) -> bool {
        self.live.as_ref().is_some_and(|live| {
            live.hosted.as_ref().zip(live.servers.get(index)).is_some_and(|(hosted, server)| hosted.removing(&server.saved.origin))
        })
    }

    fn apply_hosted_bookmarks(&mut self, bookmarks: &[Bookmark], cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut() else { return };
        let focus = live.servers.get(self.focused_server).map(|server| server.saved.origin.clone());
        let selected = match self.modal {
            Some(Modal::RemoveServer(index) | Modal::ConnectionInfo(index)) => live.servers.get(index).map(|server| server.saved.origin.clone()),
            _ => None,
        };
        live.apply_bookmarks(bookmarks);
        let new_focus = focus.as_ref().and_then(|origin| live.index_of(origin));
        self.focused_server = new_focus.unwrap_or(0);
        if let Some(origin) = selected {
            self.modal = live.index_of(&origin).and_then(|index| match self.modal {
                Some(Modal::RemoveServer(_)) => Some(Modal::RemoveServer(index)),
                Some(Modal::ConnectionInfo(_)) => Some(Modal::ConnectionInfo(index)),
                _ => None,
            });
        }
        if focus.is_some() && new_focus.is_none() {
            self.channels.clear();
            self.collapsed.clear();
            self.sync_channels();
            self.sync_chat(cx);
        }
    }
}
