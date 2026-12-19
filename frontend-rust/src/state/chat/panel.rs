//! Channel search, pins and context around a message outside the loaded timeline.

use std::time::Duration;

use gpui::{Context, ScrollHandle};
use korero_client::chat::{HistoryCursor, Message, PinCursor, Preview};

use crate::app::{KoreroApp, TextField};
use crate::state::runtime::run;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PanelKind { Search, Pins, Context }

pub struct ChatPanel {
    pub kind: PanelKind,
    pub results: Vec<Preview>,
    pub context: Vec<Message>,
    pub selected: Option<String>,
    /// The query the shown search results matched.
    pub query: String,
    /// Whether a first page has arrived, so an empty list means "nothing found".
    pub loaded: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub has_more: bool,
    pub scroll: ScrollHandle,
    /// The search or pins panel message context was opened from, restored by "Back".
    pub previous: Option<Box<ChatPanel>>,
    next: Option<Cursor>,
}

/// How long typing pauses before a search runs, as in `ChatView.svelte`.
const SEARCH_DELAY: Duration = Duration::from_millis(250);

/// Searches need at least this many characters.
pub const MIN_SEARCH: usize = 3;

#[derive(Clone)]
enum Cursor { Search(HistoryCursor), Pins(PinCursor) }

impl ChatPanel {
    fn new(kind: PanelKind) -> Self {
        Self {
            kind, results: Vec::new(), context: Vec::new(), selected: None, query: String::new(), loaded: false,
            busy: false, error: None, has_more: false, scroll: ScrollHandle::new(), previous: None, next: None,
        }
    }
}

impl KoreroApp {
    pub(crate) fn toggle_chat_panel(&mut self, kind: PanelKind, cx: &mut Context<Self>) {
        let Some(room) = &mut self.chat.room else { return };
        room.panel_revision += 1;
        if room.panel.as_ref().is_some_and(|panel| panel.kind == kind) {
            self.close_chat_panel(cx);
            return;
        }
        room.panel = Some(ChatPanel::new(kind));
        self.form.remove(&TextField::ChatSearch);
        if kind == PanelKind::Pins {
            self.load_chat_panel(false, cx);
        }
        cx.notify();
    }

    pub(crate) fn close_chat_panel(&mut self, cx: &mut Context<Self>) {
        if let Some(room) = &mut self.chat.room {
            room.panel = None;
            room.panel_revision += 1;
        }
        if self.active_field == Some(TextField::ChatSearch) {
            self.active_field = None;
            self.selected_all = None;
        }
        self.form.remove(&TextField::ChatSearch);
        cx.notify();
    }

    /// Runs the search once typing pauses; too-short queries clear the results instead.
    pub(crate) fn queue_chat_search(&mut self, cx: &mut Context<Self>) {
        let searchable = self.field_text(TextField::ChatSearch).trim().chars().count() >= MIN_SEARCH;
        let Some(room) = &mut self.chat.room else { return };
        let Some(panel) = room.panel.as_mut().filter(|panel| panel.kind == PanelKind::Search) else { return };
        room.panel_revision += 1;
        panel.error = None;
        if !searchable {
            panel.results.clear();
            panel.query.clear();
            panel.loaded = false;
            panel.busy = false;
            panel.has_more = false;
            panel.next = None;
            return;
        }
        panel.busy = true;
        let (serial, revision) = (room.serial, room.panel_revision);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DELAY).await;
            let _ = this.update(cx, |app, cx| {
                if app.chat.room.as_ref().is_some_and(|room| room.serial == serial && room.panel_revision == revision) {
                    app.load_chat_panel(false, cx);
                }
            });
        }).detach();
    }

    pub(crate) fn load_chat_panel(&mut self, more: bool, cx: &mut Context<Self>) {
        let query = self.field_text(TextField::ChatSearch).trim().to_owned();
        let Some(room) = &mut self.chat.room else { return };
        let Some(panel) = &mut room.panel else { return };
        if panel.kind == PanelKind::Context || more && (panel.busy || !panel.has_more) {
            return;
        }
        let (cursor, query) = if more {
            (panel.next.clone(), panel.query.clone())
        } else {
            (None, query)
        };
        if panel.kind == PanelKind::Search && query.chars().count() < MIN_SEARCH {
            return;
        }
        panel.busy = true;
        panel.error = None;
        room.panel_revision += 1;
        let (serial, revision, connection) = (room.serial, room.panel_revision, room.connection.clone());
        let kind = panel.kind;
        let searched = query.clone();
        let page = run(async move {
            if kind == PanelKind::Pins {
                let before = match &cursor { Some(Cursor::Pins(cursor)) => Some(cursor), _ => None };
                connection.pins(before).await.map(|page| (page.messages, page.next.map(Cursor::Pins)))
            } else {
                let before = match &cursor { Some(Cursor::Search(cursor)) => Some(cursor), _ => None };
                connection.search(&query, before).await.map(|page| (page.messages, page.next.map(Cursor::Search)))
            }
        });
        cx.spawn(async move |this, cx| {
            let result = page.await;
            let _ = this.update(cx, |app, cx| {
                let Some(room) = app.chat.room.as_mut().filter(|room| room.serial == serial && room.panel_revision == revision) else { return };
                let Some(panel) = &mut room.panel else { return };
                panel.busy = false;
                match result {
                    Ok((messages, next)) => {
                        if !more {
                            panel.results.clear();
                            panel.query = searched;
                            panel.loaded = true;
                        }
                        panel.results.extend(messages);
                        panel.has_more = next.is_some();
                        panel.next = next;
                    }
                    Err(error) => panel.error = Some(error.to_string()),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    /// Leaves message context for the search or pins it was opened from.
    pub(crate) fn chat_panel_back(&mut self, cx: &mut Context<Self>) {
        let Some(room) = &mut self.chat.room else { return };
        let Some(previous) = room.panel.take().and_then(|panel| panel.previous) else { return };
        room.panel_revision += 1;
        room.panel = Some(*previous);
        if room.panel.as_ref().is_some_and(|panel| panel.busy) {
            self.load_chat_panel(false, cx);
        }
        cx.notify();
    }

    pub(crate) fn show_chat_message(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(room) = &mut self.chat.room else { return };
        if let Some(index) = room.messages.iter().position(|entry| entry.id == id) {
            room.list.pause_following_tail();
            room.list.scroll_to_reveal_item(index);
            self.close_chat_panel(cx);
            return;
        }
        room.panel_revision += 1;
        let mut panel = ChatPanel::new(PanelKind::Context);
        panel.selected = Some(id.clone());
        panel.busy = true;
        panel.previous = room.panel.take().and_then(|previous| match previous.kind {
            PanelKind::Context => previous.previous,
            _ => Some(Box::new(previous)),
        });
        room.panel = Some(panel);
        let (serial, revision, connection) = (room.serial, room.panel_revision, room.connection.clone());
        let context = run(async move { connection.message_context(&id).await });
        cx.spawn(async move |this, cx| {
            let result = context.await;
            let _ = this.update(cx, |app, cx| {
                let Some(room) = app.chat.room.as_mut().filter(|room| room.serial == serial && room.panel_revision == revision) else { return };
                let Some(panel) = &mut room.panel else { return };
                panel.busy = false;
                match result {
                    Ok(messages) => {
                        if let Some(index) = messages.iter().position(|entry| Some(&entry.id) == panel.selected.as_ref()) {
                            panel.scroll.scroll_to_item(index);
                        }
                        panel.context = messages;
                    }
                    Err(error) => panel.error = Some(error.to_string()),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
}
