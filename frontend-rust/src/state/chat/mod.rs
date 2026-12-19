//! The selected channel's live timeline, composer and server subscription.

pub(crate) mod compose;
pub mod lightbox;
mod media;
#[cfg(feature = "video")]
mod memo;
mod panel;
#[cfg(feature = "video")]
pub(crate) mod video;

use crate::i18n::{t, t_with};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use gpui::{px, AppContext, Context, Entity, FollowMode, ListAlignment, ListState, Subscription};
use korero_client::chat::{ChatConnection, HistoryCursor, Mentions, Message, Reaction, DEFAULT_FILE_LIMIT, MAX_TEXT};
use korero_client::{Channel, Event, Origin, Snapshot};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::oneshot;

use crate::app::{KoreroApp, Modal, RoomView, Route, TextField};
use crate::rich_text::{EditorEvent, RichDoc, RichEditor, SuggestionKey};
use super::runtime::{run, runtime};

#[cfg(feature = "video")]
pub(crate) use media::AttachmentId;
pub(crate) use media::{decode_image, AttachmentRef, DraftFile, MediaKind, PreviewImage, Viewer};
pub(crate) use panel::{ChatPanel, PanelKind, MIN_SEARCH};

const TYPING_INTERVAL: Duration = Duration::from_secs(3);
const TYPING_LIFETIME: Duration = Duration::from_secs(6);
/// The longest `html` a message may carry (`maxChatHtmlLength` in the web client).
const MAX_HTML: usize = 32768;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ChannelKey {
    origin: Origin,
    account_id: String,
    channel_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ConnectionKey {
    channel: ChannelKey,
    connection_id: String,
    generation: u64,
}

impl ConnectionKey {
    fn same_connection(&self, other: &Self) -> bool {
        self.channel.origin == other.channel.origin
            && self.generation == other.generation
            && self.connection_id == other.connection_id
    }
}

/// What a pick in the emoji picker does.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum EmojiTarget {
    /// Inserts into the composer.
    Composer,
    /// Reacts to the message with this ID.
    Reaction(String),
    /// Sets the icon of the channel being edited in channel settings.
    ChannelIcon,
}

#[derive(Default)]
pub struct ChatUi {
    pub room: Option<RoomChat>,
    pub viewer: Option<gpui::Entity<Viewer>>,
    /// The full-window image viewer and its event subscription.
    pub lightbox: Option<(gpui::Entity<lightbox::Lightbox>, gpui::Subscription)>,
    pub emoji_picker: Option<EmojiTarget>,
    /// The emoji picker's grid scroll position, reset when it opens or its filter changes.
    pub emoji_scroll: gpui::UniformListScrollHandle,
    pub compose: compose::ComposeUi,
    serial: u64,
    // Serialize changes to the server's single channel.view subscription.
    watch_tail: Option<oneshot::Receiver<()>>,
    drafts: VecDeque<SavedDraft>,
    selections: HashMap<Origin, String>,
}

#[derive(Default)]
pub struct Draft {
    /// The unsent message.
    pub text: RichDoc,
    pub files: Vec<DraftFile>,
    pub reply: Option<ReplyDraft>,
    /// The message being edited and its new content. The composer shows this instead of `text`.
    pub edit: Option<(String, RichDoc)>,
}

impl Draft {
    /// What the composer shows: the edit in progress, or the unsent message.
    pub fn input(&self) -> &RichDoc {
        self.edit.as_ref().map_or(&self.text, |(_, text)| text)
    }

    pub fn input_mut(&mut self) -> &mut RichDoc {
        self.edit.as_mut().map_or(&mut self.text, |(_, text)| text)
    }

    fn is_empty(&self) -> bool {
        self.text.is_empty() && self.files.is_empty() && self.reply.is_none() && self.edit.is_none()
    }
}

pub struct ReplyDraft {
    pub id: String,
    pub sender: String,
    pub text: String,
}

struct SavedDraft {
    channel: ChannelKey,
    draft: Draft,
    sending: bool,
    error: Option<String>,
}

pub struct RoomChat {
    key: ConnectionKey,
    pub serial: u64,
    connection: ChatConnection,
    watch: bool,
    subscribed: bool,
    pub history_loading: bool,
    pub history_error: Option<String>,
    history_loaded: bool,
    older: Option<HistoryCursor>,
    pending_pushes: Vec<Event>,
    pub list: ListState,
    pub messages: Vec<Message>,
    pub draft: Draft,
    /// Edits [`Draft::input`]; its changes are copied back on every keystroke.
    pub composer: Entity<RichEditor>,
    _composer_events: Subscription,
    _suggestion_keys: Subscription,
    pub sending: bool,
    pub error: Option<String>,
    pub delete: Option<String>,
    pub acting: bool,
    pub panel: Option<ChatPanel>,
    panel_revision: u64,
    last_typing: Option<Instant>,
    typing: HashMap<String, (String, Instant)>,
    media: media::MediaCache,
}

impl RoomChat {
    fn new(key: ConnectionKey, serial: u64, connection: ChatConnection, watch: bool, cx: &mut Context<KoreroApp>) -> Self {
        let list = ListState::new(0, ListAlignment::Bottom, px(240.));
        list.set_follow_mode(FollowMode::Tail);
        let composer = cx.new(|cx| RichEditor::new(MAX_TEXT, cx));
        let events = cx.subscribe(&composer, move |app, _, event: &EditorEvent, cx| app.composer_event(serial, event, cx));
        let keys = cx.subscribe(&composer, move |app, _, key: &SuggestionKey, cx| app.chat_suggestion_key(serial, key, cx));
        Self {
            key, serial, connection, watch, subscribed: false, history_loading: true,
            history_error: None, history_loaded: false, older: None, pending_pushes: Vec::new(),
            list, messages: Vec::new(), draft: Draft::default(), composer, _composer_events: events, _suggestion_keys: keys,
            sending: false, error: None, delete: None,
            acting: false, panel: None, panel_revision: 0, last_typing: None, typing: HashMap::new(),
            media: Default::default(),
        }
    }

    /// Whether scrolling near the top should fetch the next older page by itself. A failed page
    /// waits for "Retry history" instead.
    pub fn wants_older(&self) -> bool {
        self.subscribed && self.history_loaded && self.older.is_some() && !self.history_loading && self.history_error.is_none()
    }

    pub fn ready(&self) -> bool {
        self.subscribed
    }

    pub fn typing_label(&self) -> Option<String> {
        let mut names: Vec<_> = self.typing.values().filter(|(_, at)| at.elapsed() < TYPING_LIFETIME)
            .map(|(name, _)| name.as_str()).collect();
        names.sort_unstable();
        match names.as_slice() {
            [] => None,
            [one] => Some(t_with("chat.typing.one", &[("name", &one)])),
            [one, two] => Some(t_with("chat.typing.two", &[("first", &one), ("second", &two)])),
            _ => Some(t("chat.typing.several").into()),
        }
    }

    fn insert(&mut self, message: Message) {
        if self.messages.iter().any(|existing| existing.id == message.id) {
            return;
        }
        let index = self.messages.partition_point(|entry| {
            (entry.created_at, &entry.id) < (message.created_at, &message.id)
        });
        self.messages.insert(index, message);
        self.list.splice(index..index, 1);
    }

    fn accept_history(&mut self, page: Vec<Message>) {
        // Pages can be shorter than 100 because of the server's response size budget.
        self.older = page.last().map(Message::cursor);
        let pushes = std::mem::take(&mut self.pending_pushes);
        for mut message in page.into_iter().rev() {
            if message.channel_id == self.key.channel.channel_id
                && !pushes.iter().any(|event| apply_change(&mut message, event, &self.key.channel.account_id) == Change::Delete)
            {
                self.insert(message);
            }
        }
        if !self.history_loaded {
            self.list.scroll_to_end();
        }
        self.history_loaded = true;
    }

    fn accept_push(&mut self, event: &Event) -> bool {
        if event.kind == "message.created" {
            if let Ok(message) = Message::deserialize(&event.payload) {
                self.typing.remove(&message.sender_id);
                self.insert(message);
                return true;
            }
            return false;
        }
        if !matches!(event.kind.as_str(), "message.edited" | "message.deleted" | "message.pinChanged" | "message.reactionsChanged") {
            return false;
        }
        if self.history_loading {
            self.pending_pushes.push(event.clone());
        }
        let Some(id) = event.payload["messageId"].as_str() else { return false };
        let mut changed = false;
        if let Some(index) = self.messages.iter().position(|message| message.id == id) {
            match apply_change(&mut self.messages[index], event, &self.key.channel.account_id) {
                Change::Delete => {
                    self.messages.remove(index);
                    self.list.splice(index..index + 1, 0);
                    changed = true;
                }
                Change::Updated => {
                    self.list.remeasure_items(index..index + 1);
                    changed = true;
                }
                Change::None => {}
            }
        }
        if event.kind == "message.deleted" {
            for (index, message) in self.messages.iter_mut().enumerate() {
                if mark_missing_reply(message, id) {
                    self.list.remeasure_items(index..index + 1);
                    changed = true;
                }
            }
        }
        if let Some(panel) = &mut self.panel {
            panel.context.retain_mut(|message| {
                let change = apply_change(message, event, &self.key.channel.account_id);
                changed |= change != Change::None;
                change != Change::Delete
            });
            if event.kind == "message.deleted" || (panel.kind == PanelKind::Pins
                && event.kind == "message.pinChanged" && event.payload["pinnedAt"].is_null())
            {
                let count = panel.results.len();
                panel.results.retain(|message| message.id != id);
                changed |= panel.results.len() != count;
            }
        }
        changed
    }
}

#[derive(PartialEq, Eq)]
enum Change { None, Updated, Delete }

fn mark_missing_reply(message: &mut Message, id: &str) -> bool {
    if let Some(reply) = message.reply_to.as_mut().filter(|reply| reply.id == id) {
        reply.missing = true;
        return true;
    }
    false
}

fn apply_change(message: &mut Message, event: &Event, account: &str) -> Change {
    let payload = &event.payload;
    let id = payload["messageId"].as_str().unwrap_or_default();
    if message.id != id {
        return if event.kind == "message.deleted" && mark_missing_reply(message, id) { Change::Updated } else { Change::None };
    }
    match event.kind.as_str() {
        "message.deleted" => return Change::Delete,
        "message.edited" => {
            let Some(text) = payload["text"].as_str() else { return Change::None };
            message.text = text.to_owned();
            message.html = payload["html"].as_str().map(str::to_owned);
            message.edited_at = payload["editedAt"].as_i64();
            if let Ok(mentions) = Mentions::deserialize(&payload["mentions"]) {
                message.mentions = mentions;
            }
        }
        "message.pinChanged" => message.pinned_at = payload["pinnedAt"].as_i64(),
        "message.reactionsChanged" => {
            let (Some(emoji), Some(count)) = (payload["emoji"].as_str(), payload["count"].as_u64().and_then(|count| u32::try_from(count).ok())) else {
                return Change::None;
            };
            let mine = payload["accountId"].as_str() == Some(account);
            let me = payload["reacted"].as_bool().unwrap_or(false);
            if count == 0 {
                message.reactions.retain(|reaction| reaction.emoji != emoji);
            } else if let Some(reaction) = message.reactions.iter_mut().find(|item| item.emoji == emoji) {
                reaction.count = count;
                if mine {
                    reaction.me = me;
                }
            } else {
                message.reactions.push(Reaction { emoji: emoji.into(), count, me: mine && me });
            }
        }
        _ => return Change::None,
    }
    Change::Updated
}

impl KoreroApp {
    pub(crate) fn chat_channel(&self) -> Option<(&Snapshot, &Channel)> {
        let snapshot = self.focused_snapshot()?;
        let id = self.channels.get(self.selected_channel)?.remote_id.as_deref()?;
        Some((snapshot, snapshot.channel(id)?))
    }

    pub(crate) fn chat_can_send(&self) -> bool {
        self.chat.room.as_ref().is_some_and(RoomChat::ready) && self.chat_channel().is_some_and(|(snapshot, channel)| channel.can_chat.unwrap_or_else(|| {
            snapshot.channel_id.as_deref() == Some(channel.id.as_str()) && snapshot.can_send_text != Some(false)
        }))
    }

    pub(crate) fn chat_can_attach(&self) -> bool {
        self.chat_can_send() && self.chat_channel().is_some_and(|(snapshot, channel)| {
            channel.can_attach_files.unwrap_or(snapshot.channel_id.as_deref() == Some(channel.id.as_str()) && snapshot.can_attach_files)
        })
    }

    pub(crate) fn chat_file_limit(&self) -> u64 {
        self.focused_snapshot().and_then(|snapshot| snapshot.max_attachment_bytes).unwrap_or(DEFAULT_FILE_LIMIT)
    }

    pub(crate) fn remembered_chat_channel(&self, origin: &Origin) -> Option<&str> {
        self.chat.selections.get(origin).map(String::as_str)
    }

    pub(crate) fn forget_chat(&mut self) {
        self.chat.drafts.clear();
        self.chat.selections.clear();
    }

    pub(crate) fn forget_server_chat(&mut self, origin: &Origin) {
        self.chat.drafts.retain(|draft| &draft.channel.origin != origin);
        self.chat.selections.remove(origin);
    }

    fn chat_target(&self) -> Option<(ConnectionKey, ChatConnection, bool)> {
        if self.route != Route::Workspace || self.room_view != RoomView::Chat {
            return None;
        }
        let (snapshot, channel) = self.chat_channel()?;
        let joined = snapshot.channel_id.as_deref() == Some(channel.id.as_str());
        if !channel.can_chat.unwrap_or(joined) {
            return None;
        }
        let server = self.focused_live()?;
        let key = ConnectionKey {
            channel: ChannelKey { origin: server.saved.origin.clone(), account_id: snapshot.account.id.clone(), channel_id: channel.id.clone() },
            connection_id: snapshot.connection_id.clone(),
            generation: server.view.as_ref()?.generation,
        };
        let socket = ChatConnection::new(server.session.clone()?, key.generation, key.connection_id.clone(), channel.id.clone());
        Some((key, socket, channel.can_chat.is_some()))
    }

    pub(crate) fn sync_chat(&mut self, cx: &mut Context<Self>) {
        if let (Some(server), Some(channel)) = (self.focused_live(), self.channels.get(self.selected_channel)) {
            if let Some(id) = channel.remote_id.clone() {
                self.chat.selections.insert(server.saved.origin.clone(), id);
            }
        }
        let target = self.chat_target();
        if target.as_ref().map(|(key, _, _)| key) != self.chat.room.as_ref().map(|room| &room.key) {
            self.switch_chat(target, cx);
        }
    }

    fn switch_chat(&mut self, target: Option<(ConnectionKey, ChatConnection, bool)>, cx: &mut Context<Self>) {
        self.close_chat_viewer(cx);
        self.close_chat_lightbox(cx);
        if matches!(self.active_field, Some(TextField::ChatSearch | TextField::EmojiSearch)) {
            self.active_field = None;
            self.selected_all = None;
        }
        if self.modal == Some(Modal::DeleteMessage) {
            self.modal = None;
        }
        self.form.remove(&TextField::ChatSearch);
        let old_watch = self.chat.room.take().and_then(|mut room| {
            room.media.clear(cx);
            if !room.draft.is_empty() {
                if self.chat.drafts.len() >= 12 {
                    if let Some(index) = self.chat.drafts.iter().position(|draft| !draft.sending) {
                        self.chat.drafts.remove(index);
                    }
                }
                self.chat.drafts.push_back(SavedDraft {
                    channel: room.key.channel.clone(), draft: room.draft, sending: room.sending, error: room.error,
                });
            }
            room.watch.then_some((room.key, room.connection))
        });
        self.chat.serial += 1;
        let serial = self.chat.serial;
        let next_watch = target.map(|(key, connection, watch)| {
            let saved = self.chat.drafts.iter().position(|saved| saved.channel == key.channel)
                .and_then(|index| self.chat.drafts.remove(index));
            let mut room = RoomChat::new(key.clone(), serial, connection.clone(), watch, cx);
            if let Some(saved) = saved {
                room.draft = saved.draft;
                room.sending = saved.sending;
                room.error = saved.error;
                let doc = room.draft.input().clone();
                room.composer.update(cx, |composer, cx| composer.set_doc(doc, cx));
            }
            self.chat.room = Some(room);
            (key, connection, watch)
        });
        let previous = self.chat.watch_tail.take();
        let (done, tail) = oneshot::channel();
        self.chat.watch_tail = Some(tail);
        let watched = run(async move {
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            if let Some((old, connection)) = old_watch {
                if !next_watch.as_ref().is_some_and(|(key, _, watch)| *watch && key.same_connection(&old)) {
                    let _ = connection.follow(false).await;
                }
            }
            let result = match next_watch {
                Some((_, connection, true)) => connection.follow(true).await,
                _ => Ok(()),
            };
            let _ = done.send(());
            result
        });
        cx.spawn(async move |this, cx| {
            let result = watched.await;
            let _ = this.update(cx, |app, cx| app.chat_subscribed(serial, result, cx));
        }).detach();
    }

    fn chat_subscribed(&mut self, serial: u64, result: korero_client::Result<()>, cx: &mut Context<Self>) {
        let Some(room) = self.chat.room.as_mut().filter(|room| room.serial == serial) else { return };
        room.history_loading = false;
        room.pending_pushes.clear();
        match result {
            Ok(()) => {
                room.subscribed = true;
                self.load_chat_history(cx);
            }
            Err(error) => room.history_error = Some(error.to_string()),
        }
        cx.notify();
    }

    pub(crate) fn load_chat_history(&mut self, cx: &mut Context<Self>) {
        let use_id = self.focused_snapshot().is_some_and(|snapshot| snapshot.message_history_cursor);
        let Some(room) = self.chat.room.as_mut().filter(|room| !room.history_loading) else { return };
        if !room.subscribed {
            self.switch_chat(self.chat_target(), cx);
            cx.notify();
            return;
        }
        if room.history_loaded && room.older.is_none() {
            return;
        }
        room.history_loading = true;
        room.history_error = None;
        let (serial, connection, cursor) = (room.serial, room.connection.clone(), room.older.clone());
        let history = run(async move { connection.history(cursor.as_ref(), use_id).await });
        cx.spawn(async move |this, cx| {
            let result = history.await;
            let _ = this.update(cx, |app, cx| {
                let Some(room) = app.chat.room.as_mut().filter(|room| room.serial == serial) else { return };
                room.history_loading = false;
                match result {
                    Ok(page) => room.accept_history(page),
                    Err(error) => {
                        room.pending_pushes.clear();
                        room.history_error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub(crate) fn chat_event(&mut self, origin: &Origin, generation: u64, connection_id: &str, event: &Event, cx: &mut Context<Self>) {
        let Some(room) = self.chat.room.as_mut().filter(|room| {
            let key = &room.key;
            &key.channel.origin == origin && key.generation == generation && key.connection_id == connection_id
        }) else { return };
        if let Some(channel_id) = event.payload["channelId"].as_str() {
            if room.key.channel.channel_id != channel_id {
                return;
            }
        } else if !matches!(event.kind.as_str(), "message.deleted" | "message.edited") {
            return;
        }
        match event.kind.as_str() {
            "channel.viewEnded" => {
                self.switch_chat(None, cx);
                cx.notify();
            }
            "chat.typing" => {
                let (Some(id), Some(name)) = (event.payload["accountId"].as_str(), event.payload["displayName"].as_str()) else { return };
                if id == room.key.channel.account_id {
                    return;
                }
                let serial = room.serial;
                let at = Instant::now();
                let id = id.to_owned();
                room.typing.insert(id.clone(), (name.to_owned(), at));
                let expires = cx.background_executor().timer(TYPING_LIFETIME);
                cx.spawn(async move |this, cx| {
                    expires.await;
                    let _ = this.update(cx, |app, cx| {
                        let Some(room) = app.chat.room.as_mut().filter(|room| room.serial == serial) else { return };
                        if room.typing.get(&id).is_some_and(|(_, last)| *last == at) {
                            room.typing.remove(&id);
                            cx.notify();
                        }
                    });
                }).detach();
                cx.notify();
            }
            _ => {
                let deleted = (event.kind == "message.deleted").then(|| event.payload["messageId"].as_str()).flatten();
                let changed = room.accept_push(event);
                if let Some(id) = deleted {
                    room.media.remove_message(id, cx);
                    self.close_chat_lightbox_for(id, cx);
                    if self.chat.viewer.as_ref().is_some_and(|viewer| viewer.read(cx).file.id.message_id == id) {
                        self.close_chat_viewer(cx);
                    }
                }
                if changed {
                    cx.notify();
                }
            }
        }
    }

    pub(crate) fn chat_typing(&mut self) {
        if !self.chat_can_send() {
            return;
        }
        let Some(room) = self.chat.room.as_mut() else { return };
        if room.draft.input().text().trim().is_empty() || room.draft.edit.is_some() || room.sending
            || room.last_typing.is_some_and(|last| last.elapsed() < TYPING_INTERVAL)
        {
            return;
        }
        room.last_typing = Some(Instant::now());
        let (connection, channel) = (room.connection.clone(), room.key.channel.channel_id.clone());
        runtime().spawn(async move { let _ = connection.request::<Value>("chat.typing", json!({ "channelId": channel })).await; });
    }

    pub(crate) fn send_chat_message(&mut self, cx: &mut Context<Self>) {
        if !self.chat_can_send() {
            return;
        }
        let can_attach = self.chat_can_attach();
        let limit = self.chat_file_limit();
        let emojis: Vec<(String, String)> = self.custom_emojis().iter()
            .filter(|emoji| emoji.kind == korero_client::administration::EmojiKind::Emoji)
            .map(|emoji| (emoji.name.clone(), emoji.id.clone())).collect();
        let Some(room) = self.chat.room.as_mut().filter(|room| !room.sending) else { return };
        let input = typed_shortcodes(room.draft.input(), &emojis);
        let text = input.plain_text().trim().to_owned();
        let html = (input.is_formatted() && !text.is_empty()).then(|| input.to_html());
        let (accounts, roles) = input.mentions();
        let mentions = Mentions { accounts, roles };
        if html.as_ref().is_some_and(|html| html.len() > MAX_HTML) {
            room.error = Some(t("native.state.chat.thisMessageHasTooMuch").into());
            cx.notify();
            return;
        }
        let editing = room.draft.edit.as_ref().map(|(id, _)| id.clone());
        let files = if editing.is_some() { Vec::new() } else { room.draft.files.clone() };
        if text.is_empty() && files.is_empty() && !editing.as_ref().is_some_and(|id| {
            room.messages.iter().any(|message| message.id == *id && !message.attachments.is_empty())
        }) {
            return;
        }
        if !can_attach && !files.is_empty() {
            room.error = Some(t("native.state.chat.youDontHavePermissionTo").into());
            cx.notify();
            return;
        }
        room.sending = true;
        room.error = None;
        let reply = room.draft.reply.as_ref().map(|reply| reply.id.clone());
        let channel = room.key.channel.clone();
        let connection = room.connection.clone();
        let edited = editing.is_some();
        let send = run(async move {
            if let Some(id) = editing {
                connection.edit(&id, &text, html.as_deref(), &mentions).await.map_err(|error| error.to_string())
            } else {
                let files = if files.is_empty() { Vec::new() } else {
                    tokio::task::spawn_blocking(move || files.iter().map(|file| file.read(limit)).collect::<Result<Vec<_>, _>>())
                        .await.map_err(|error| error.to_string())??
                };
                connection.send(&text, html.as_deref(), reply.as_deref(), Some(&mentions), files).await.map(|_| ()).map_err(|error| error.to_string())
            }
        });
        cx.spawn(async move |this, cx| {
            let result = send.await;
            let _ = this.update(cx, |app, cx| {
                if let Some(room) = app.chat.room.as_mut().filter(|room| room.key.channel == channel && room.sending) {
                    room.sending = false;
                    if result.is_ok() && !edited {
                        room.list.scroll_to_end();
                    }
                    room.error = send_result(&mut room.draft, edited, result);
                    let doc = room.draft.input().clone();
                    room.composer.update(cx, |composer, cx| composer.set_doc(doc, cx));
                    cx.notify();
                } else if let Some(saved) = app.chat.drafts.iter_mut().find(|saved| saved.channel == channel && saved.sending) {
                    saved.sending = false;
                    saved.error = send_result(&mut saved.draft, edited, result);
                }
            });
        }).detach();
        cx.notify();
    }

    pub(crate) fn chat_action(&mut self, action: &'static str, payload: Value, cx: &mut Context<Self>) {
        let Some(room) = self.chat.room.as_mut().filter(|room| !room.acting) else { return };
        room.acting = true;
        room.error = None;
        let (serial, connection) = (room.serial, room.connection.clone());
        let result = run(async move { connection.request::<Value>(action, payload).await });
        cx.spawn(async move |this, cx| {
            let result = result.await;
            let _ = this.update(cx, |app, cx| {
                let Some(room) = app.chat.room.as_mut().filter(|room| room.serial == serial) else { return };
                room.acting = false;
                match result {
                    Ok(_) if action == "message.delete" && app.modal == Some(Modal::DeleteMessage) => app.close_modal(cx),
                    Ok(_) => {}
                    Err(error) => room.error = Some(error.to_string()),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
}

impl KoreroApp {
    fn composer_event(&mut self, serial: u64, event: &EditorEvent, cx: &mut Context<Self>) {
        let Some(room) = self.chat.room.as_mut().filter(|room| room.serial == serial) else { return };
        match event {
            EditorEvent::Changed => {
                *room.draft.input_mut() = room.composer.read(cx).doc().clone();
                self.chat.compose.mention_index = 0;
                if self.checks.contains("chat.typing") {
                    self.chat_typing();
                }
                cx.notify();
            }
            EditorEvent::Submit => {
                if !self.complete_chat_mention(cx) {
                    self.send_chat_message(cx);
                }
            }
            EditorEvent::Focus => cx.notify(),
            EditorEvent::Cancel => {
                let composing = room.draft.edit.is_some() || room.draft.reply.is_some();
                let (sending, panel) = (room.sending, room.panel.is_some());
                if self.dismiss_chat_mention(cx) {
                } else if self.chat.emoji_picker.take().is_some() {
                } else if composing {
                    if !sending {
                        self.cancel_compose_mode(cx);
                    }
                } else if panel {
                    self.close_chat_panel(cx);
                }
                cx.notify();
            }
            EditorEvent::PasteFiles(item) => {
                let item = item.clone();
                self.paste_chat_files(&item, cx);
            }
        }
    }

    /// Ends editing a message (restoring the unsent draft), or else drops the reply.
    pub(crate) fn cancel_compose_mode(&mut self, cx: &mut Context<Self>) {
        let Some(room) = &mut self.chat.room else { return };
        if room.draft.edit.take().is_some() {
            let doc = room.draft.text.clone();
            room.composer.update(cx, |composer, cx| composer.set_doc(doc, cx));
        } else {
            room.draft.reply = None;
        }
        room.error = None;
        cx.notify();
    }

    /// Starts editing message `id`, showing its text and formatting in the composer.
    pub(crate) fn edit_chat_message(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(room) = self.chat.room.as_mut().filter(|room| !room.sending) else { return };
        let Some(message) = room.messages.iter().find(|message| message.id == id) else { return };
        let doc = message.html.as_deref().map(|html| crate::rich_text::html::parse(html).doc)
            .filter(|doc| !doc.text().trim().is_empty())
            .unwrap_or_else(|| RichDoc::from_plain(&message.text));
        room.draft.edit = Some((id.to_owned(), doc.clone()));
        room.composer.update(cx, |composer, cx| composer.set_doc(doc, cx));
    }
}

/// `draft` with typed `:name:` shortcodes of the server's emojis turned into emoji atoms, outside
/// code (`replaceTypedShortcodes` in `custom-emojis.ts`). `emojis` holds names and IDs.
fn typed_shortcodes(draft: &RichDoc, emojis: &[(String, String)]) -> RichDoc {
    use crate::rich_text::{Atom, BlockKind, Marks, EMOJI_PLACEHOLDER};
    let mut doc = draft.clone();
    if emojis.is_empty() || !doc.text().contains(':') {
        return doc;
    }
    let text = doc.text().to_owned();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(index) = text[from..].find(':') {
        let start = from + index;
        let name_len = text[start + 1..].bytes().take_while(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_').count();
        let end = start + 1 + name_len;
        if (2..=32).contains(&name_len) && text[end..].starts_with(':') {
            let name = &text[start + 1..end];
            if let Some((_, id)) = emojis.iter().find(|(candidate, _)| candidate == name) {
                found.push((start..end + 1, name.to_owned(), id.clone()));
                from = end + 1;
                continue;
            }
        }
        from = start + 1;
    }
    for (range, name, id) in found.into_iter().rev() {
        let line = doc.kind(doc.line_index(range.start));
        let marks = doc.marks_of(range.start);
        let inside_atom = doc.atoms().iter().any(|(atom, _)| atom.start < range.end && range.start < atom.end);
        if line == BlockKind::CodeBlock || marks.contains(Marks::CODE) || inside_atom {
            continue;
        }
        doc.insert_atom(range, EMOJI_PLACEHOLDER, marks, Atom::Emoji { id, name });
    }
    doc
}

fn send_result(draft: &mut Draft, edited: bool, result: Result<(), String>) -> Option<String> {
    match result {
        Ok(()) if edited => draft.edit = None,
        Ok(()) => *draft = Draft::default(),
        Err(error) => return Some(error),
    }
    None
}
