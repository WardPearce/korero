//! Each server's custom emoji and sticker catalog (`loadCustomEmojis` in the SDK's session) and a
//! process-wide cache of their decoded images (`createCustomEmojiImageCache`), which the rich
//! text layout reads while painting.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use gpui::{Context, RenderImage};
use korero_client::administration::{CustomEmoji, EmojiCatalog, EmojiKind};
use korero_client::{Event, Origin};

use super::chat::decode_image;
use super::runtime::run;
use crate::app::KoreroApp;
use crate::rich_text::doc::is_custom_emoji_id;

const MAX_IMAGES: usize = 512;
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// Stickers show at up to 200px; emojis are drawn far smaller.
const IMAGE_SIDE: u32 = 400;

/// One server's catalog while it is listed and kept current.
#[derive(Default)]
pub struct EmojiCatalogState {
    pub items: Option<Vec<CustomEmoji>>,
    /// Changes pushed while the list request is out, applied to its result.
    changes: Option<BTreeMap<String, Option<CustomEmoji>>>,
}

impl EmojiCatalogState {
    fn apply(&mut self, id: &str, item: Option<CustomEmoji>) {
        if let Some(changes) = &mut self.changes {
            changes.insert(id.to_owned(), item.clone());
        }
        let Some(items) = &mut self.items else { return };
        items.retain(|existing| existing.id != id);
        if let Some(item) = item {
            items.push(item);
        }
    }
}

enum Entry {
    Loading,
    Ready(Arc<RenderImage>),
    Failed(Instant),
}

#[derive(Default)]
struct Images {
    entries: HashMap<String, Entry>,
    order: VecDeque<String>,
}

fn images() -> std::sync::MutexGuard<'static, Images> {
    static IMAGES: OnceLock<Mutex<Images>> = OnceLock::new();
    IMAGES.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The loaded image for emoji or sticker `id`, if any.
pub fn image(id: &str) -> Option<Arc<RenderImage>> {
    match images().entries.get(id) {
        Some(Entry::Ready(image)) => Some(image.clone()),
        _ => None,
    }
}

/// Whether `id` failed to load recently, such as after it was deleted.
pub fn failed(id: &str) -> bool {
    matches!(images().entries.get(id), Some(Entry::Failed(at)) if at.elapsed() < RETRY_AFTER)
}

/// Marks `id` as loading and returns true when nothing has it or is fetching it.
fn claim(id: &str) -> bool {
    let mut images = images();
    match images.entries.get(id) {
        Some(Entry::Loading | Entry::Ready(_)) => false,
        Some(Entry::Failed(at)) if at.elapsed() < RETRY_AFTER => false,
        _ => {
            images.entries.insert(id.to_owned(), Entry::Loading);
            true
        }
    }
}

/// Stores a load's outcome, returning images pushed out of the cache for the caller to free.
fn store(id: &str, image: Option<Arc<RenderImage>>) -> Vec<Arc<RenderImage>> {
    let mut images = images();
    let entry = image.map_or_else(|| Entry::Failed(Instant::now()), Entry::Ready);
    images.entries.insert(id.to_owned(), entry);
    images.order.retain(|existing| existing != id);
    images.order.push_back(id.to_owned());
    let mut evicted = Vec::new();
    while images.order.len() > MAX_IMAGES {
        let Some(oldest) = images.order.pop_front() else { break };
        if let Some(Entry::Ready(image)) = images.entries.remove(&oldest) {
            evicted.push(image);
        }
    }
    evicted
}

/// The emoji ID of a `custom:<id>` reaction (`parseCustomReaction`).
pub fn custom_reaction(value: &str) -> Option<&str> {
    value.strip_prefix("custom:").filter(|id| is_custom_emoji_id(id))
}

impl KoreroApp {
    /// The focused server's catalog: emojis and stickers, empty until listed.
    pub(crate) fn custom_emojis(&self) -> &[CustomEmoji] {
        self.focused_live().and_then(|server| server.emojis.items.as_deref()).unwrap_or(&[])
    }

    pub(crate) fn custom_emoji(&self, id: &str) -> Option<&CustomEmoji> {
        self.custom_emojis().iter().find(|emoji| emoji.id == id)
    }

    /// The focused server's catalog entries of `kind`, sorted by name.
    pub(crate) fn custom_emojis_of(&self, kind: EmojiKind) -> Vec<CustomEmoji> {
        let mut items: Vec<_> = self.custom_emojis().iter().filter(|emoji| emoji.kind == kind).cloned().collect();
        items.sort_by(|first, second| first.name.cmp(&second.name));
        items
    }

    /// Lists server `index`'s catalog when its snapshot says it has one and it isn't listed yet.
    pub(crate) fn sync_custom_emojis(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut() else { return };
        let Some(server) = live.servers.get_mut(index) else { return };
        let Some(snapshot) = server.snapshot() else { return };
        if let Some(items) = snapshot.custom_emojis.clone() {
            server.emojis.items = Some(items);
            server.emojis.changes = None;
            return;
        }
        if !snapshot.custom_emoji_catalog || server.emojis.items.is_some() || server.emojis.changes.is_some() {
            return;
        }
        let Some(session) = server.session.clone() else { return };
        let origin = server.saved.origin.clone();
        server.emojis.changes = Some(BTreeMap::new());
        let request = run(async move { session.get_json::<EmojiCatalog>("/api/v1/emojis").await });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |app, cx| {
                let Some(server) = app.live.as_mut().and_then(|live| live.index_of(&origin).map(|index| &mut live.servers[index])) else { return };
                // A failure leaves the catalog unlisted; the next snapshot retries.
                let changes = server.emojis.changes.take().unwrap_or_default();
                if let Ok(catalog) = result {
                    let mut items: BTreeMap<_, _> = catalog.custom_emojis.into_iter().map(|item| (item.id.clone(), item)).collect();
                    for (id, change) in changes {
                        match change {
                            Some(item) => { items.insert(id, item); }
                            None => { items.remove(&id); }
                        }
                    }
                    server.emojis.items = Some(items.into_values().collect());
                    cx.notify();
                }
            });
        }).detach();
    }

    /// Keeps a server's catalog current from `emoji.updated` and `emoji.deleted` pushes.
    pub(crate) fn custom_emoji_event(&mut self, origin: &Origin, event: &Event, cx: &mut Context<Self>) {
        let Some(server) = self.live.as_mut().and_then(|live| live.index_of(origin).map(|index| &mut live.servers[index])) else { return };
        match event.kind.as_str() {
            "emoji.updated" => {
                if let Ok(item) = serde_json::from_value::<CustomEmoji>(event.payload.clone()) {
                    let id = item.id.clone();
                    server.emojis.apply(&id, Some(item));
                    cx.notify();
                }
            }
            "emoji.deleted" => {
                if let Some(id) = event.payload["id"].as_str() {
                    server.emojis.apply(id, None);
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// The image for emoji or sticker `id` on the focused server, fetching it when needed.
    pub(crate) fn custom_emoji_image(&mut self, id: &str, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        if let Some(image) = image(id) {
            return Some(image);
        }
        self.load_custom_emoji(id, cx);
        None
    }

    pub(crate) fn load_custom_emoji(&mut self, id: &str, cx: &mut Context<Self>) {
        if !is_custom_emoji_id(id) {
            return;
        }
        let Some(session) = self.focused_live().and_then(|server| server.session.clone()) else { return };
        // A deleted emoji keeps its ID in old messages; there is nothing to fetch.
        if self.focused_live().is_some_and(|server| server.emojis.items.as_ref().is_some_and(|items| !items.iter().any(|item| item.id == id))) {
            return;
        }
        if !claim(id) {
            return;
        }
        let size = self.custom_emoji(id).map_or(4 * 1024 * 1024, |item| item.size);
        let key = id.to_owned();
        let request = run(async move {
            let bytes = session.custom_emoji_image(&key, size).await.map_err(|error| error.to_string())?;
            tokio::task::spawn_blocking(move || decode_image(&bytes, IMAGE_SIDE, IMAGE_SIDE)).await.map_err(|error| error.to_string())?
        });
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |_, cx| {
                for image in store(&id, result.ok()) {
                    cx.drop_image(image, None);
                }
                cx.notify();
            });
        }).detach();
    }
}
