use crate::i18n::t;
use gpui::{prelude::FluentBuilder, ClipboardItem, Context, Window};
use korero_client::chat::Message;
use serde_json::json;

use crate::app::{KoreroApp, Modal};
use crate::components::{Menu, MenuItem};
use crate::state::chat::{EmojiTarget, ReplyDraft};

use super::live::{preview_text, sender_name};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MessageAction {
    Reply,
    React,
    Edit,
    Pin,
    Delete,
}

impl MessageAction {
    pub(super) fn label(self, message: &Message) -> &'static str {
        match self {
            Self::Reply => t("chat.message.reply"),
            Self::React => t("chat.message.addReaction"),
            Self::Edit => t("chat.message.edit"),
            Self::Pin if message.pinned_at.is_some() => t("chat.message.unpin"),
            Self::Pin => t("chat.message.pin"),
            Self::Delete => t("chat.message.delete"),
        }
    }

    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::Reply => "corner-up-left",
            Self::React => "smile-plus",
            Self::Edit => "pencil",
            Self::Pin => "pin",
            Self::Delete => "trash-2",
        }
    }

    pub(super) fn disabled(self, acting: bool) -> bool {
        acting && matches!(self, Self::React | Self::Pin | Self::Delete)
    }
}

impl KoreroApp {
    pub(super) fn message_actions(&self, message: &Message) -> impl Iterator<Item = MessageAction> {
        let (mut own, mut pin, mut react, mut delete) = (false, false, false, false);
        if let Some((snapshot, channel)) = self.chat_channel() {
            own = message.sender_id == snapshot.account.id;
            pin = channel.can_pin_messages;
            react = channel.message_reactions;
            delete = own || channel.can_delete_messages;
        }
        let send = self.chat_can_send() && self.chat.room.as_ref().is_some_and(|room| !room.sending);
        [
            (MessageAction::Reply, send),
            (MessageAction::React, react),
            (MessageAction::Edit, send && own && message.sticker_id.is_none()),
            (MessageAction::Pin, pin),
            (MessageAction::Delete, delete),
        ].into_iter().filter_map(|(action, allowed)| allowed.then_some(action))
    }

    pub(super) fn chat_message_menu(&self, serial: u64, message: &Message, selected: Option<String>, name: &str, cx: &mut Context<Self>) -> Menu {
        let mut menu = Menu::new()
            .when_some(selected, |menu, text| menu.item(copy_text(t("native.chat.messageMenu.copySelection"), text)))
            .when(!message.text.trim().is_empty(), |menu| menu.item(copy_text(t("chat.message.copyText"), message.text.clone())))
            .separator();
        let acting = self.chat.room.as_ref().is_some_and(|room| room.acting);
        for action in self.message_actions(message) {
            let id = message.id.clone();
            let item = MenuItem::new(action.label(message), cx.listener(move |app, _, window, cx| {
                app.run_message_action(serial, &id, action, window, cx);
            })).icon(action.icon()).disabled(action.disabled(acting));
            menu = if action == MessageAction::Delete { menu.separator().item(item.destructive()) } else { menu.item(item) };
        }
        if self.can_read_messages_aloud() && !message.text.trim().is_empty() {
            let (name, text) = (name.to_owned(), message.text.clone());
            menu = menu.separator().item(MenuItem::new(t("chat.message.readAloud"), cx.listener(move |app, _, _, cx| {
                app.read_message_aloud(&name, &text, cx);
            })).icon("volume-2"))
                .item(MenuItem::new(t("chat.message.stopReading"), cx.listener(|app, _, _, _| app.stop_speech())).icon("square"));
        }
        menu
    }

    pub(super) fn run_message_action(&mut self, serial: u64, id: &str, action: MessageAction, window: &mut Window, cx: &mut Context<Self>) {
        let Some(room) = self.chat.room.as_ref().filter(|room| room.serial == serial && !action.disabled(room.acting)) else { return };
        let Some(message) = room.messages.iter().find(|message| message.id == id) else { return };
        if !self.message_actions(message).any(|allowed| allowed == action) {
            return;
        }
        match action {
            MessageAction::Reply => {
                let Some((snapshot, _)) = self.chat_channel() else { return };
                let reply = ReplyDraft {
                    id: id.to_owned(),
                    sender: sender_name(snapshot, &message.sender_id, message.sender_name.as_deref()),
                    text: preview_text(&message.text, message.attachments.first().map(|file| file.name.as_str()), message.sticker_id.is_some()),
                };
                if room.draft.edit.is_some() {
                    self.cancel_compose_mode(cx);
                }
                if let Some(room) = &mut self.chat.room {
                    room.draft.reply = Some(reply);
                }
                self.focus_composer(window, cx);
            }
            MessageAction::React => self.toggle_emoji_picker(EmojiTarget::Reaction(id.to_owned()), cx),
            MessageAction::Edit => {
                self.edit_chat_message(id, cx);
                self.focus_composer(window, cx);
            }
            MessageAction::Pin => {
                let payload = json!({ "channelId": message.channel_id, "messageId": id, "pinned": message.pinned_at.is_none() });
                self.chat_action("message.pin", payload, cx);
            }
            MessageAction::Delete => {
                if let Some(room) = &mut self.chat.room {
                    room.delete = Some(id.to_owned());
                    room.error = None;
                }
                self.active_field = None;
                self.open_modal(Modal::DeleteMessage, cx);
            }
        }
    }
}

pub(super) fn copy_text(label: &'static str, text: impl Into<String>) -> MenuItem {
    let text = text.into();
    MenuItem::new(label, move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))).icon("copy")
}
