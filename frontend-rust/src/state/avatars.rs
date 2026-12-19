//! Profile pictures for avatars across the app (`Avatar.svelte` and the web client's
//! `profilePictureCache`). Each is fetched once per server, account and picture revision.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{Context, RenderImage};

use super::runtime::run;
use crate::app::KoreroApp;
use crate::components::Avatar;

/// A loaded (or loading) picture.
pub struct Picture {
    /// The revision (`avatarId`) this entry is for.
    revision: String,
    /// The picture on screen. While a new revision loads this is still the old one, so avatars
    /// don't flash back to initials.
    image: Option<Arc<RenderImage>>,
}

/// Pictures by server origin and account ID.
pub type Pictures = HashMap<(String, String), Picture>;

impl KoreroApp {
    /// The server's picture of `account_id`, fetching it when it's new or has changed.
    /// `None` when the account has no picture, before it loads, or when it can't be loaded.
    fn profile_picture(&self, index: usize, account_id: &str, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let server = self.live.as_ref()?.servers.get(index)?;
        let snapshot = server.snapshot()?;
        let revision = if account_id == snapshot.account.id {
            snapshot.account.avatar_id.clone()
        } else {
            snapshot.presence.iter().find(|presence| presence.account_id == account_id).and_then(|presence| presence.avatar_id.clone())
        };
        let key = (server.saved.origin.to_string(), account_id.to_owned());
        let mut pictures = self.pictures.borrow_mut();
        let Some(revision) = revision else {
            pictures.remove(&key);
            return None;
        };
        if let Some(picture) = pictures.get(&key).filter(|picture| picture.revision == revision) {
            return picture.image.clone();
        }
        let session = server.session.clone()?;
        let shown = pictures.get(&key).and_then(|picture| picture.image.clone());
        pictures.insert(key.clone(), Picture { revision: revision.clone(), image: shown.clone() });
        let account = account_id.to_owned();
        cx.spawn(async move |this, cx| {
            let result = run(async move {
                let token = session.tokens().access_token().await?;
                session.http().picture(&token, &account).await
            })
            .await;
            let image = result.ok().flatten().and_then(|png| super::picture::decode(&png).ok());
            let _ = this.update(cx, |app, cx| {
                // Ignore a reply for a revision that's since been replaced.
                if let Some(picture) = app.pictures.borrow_mut().get_mut(&key).filter(|picture| picture.revision == revision) {
                    picture.image = image;
                }
                cx.notify();
            });
        })
        .detach();
        shown
    }

    /// An avatar for someone on the focused server, with their profile picture when they have one.
    pub fn account_avatar(&self, name: &str, account_id: Option<&str>, size: f32, cx: &mut Context<Self>) -> Avatar {
        self.account_avatar_on(self.focused_server, name, account_id, size, cx)
    }

    /// An avatar for someone on the given server, even when another server is focused.
    pub(crate) fn account_avatar_on(&self, index: usize, name: &str, account_id: Option<&str>, size: f32, cx: &mut Context<Self>) -> Avatar {
        let image = account_id.and_then(|account| self.profile_picture(index, account, cx));
        Avatar::new(name.to_owned()).size(size).image(image)
    }
}
