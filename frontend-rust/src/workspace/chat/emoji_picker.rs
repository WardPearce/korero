//! `EmojiPicker.svelte`: a searchable emoji grid by category, with a recently used row. It
//! inserts into the composer, reacts to a message, or sets a channel's icon.

use crate::i18n::t;
use std::rc::Rc;

use gpui::{div, prelude::*, px, uniform_list, AnyElement, Context, Focusable, FontWeight, ScrollStrategy, SharedString, Window};
use serde_json::json;

use crate::app::{KoreroApp, RoomView, TextField};
use crate::components::{IconButton, Popover, Side};
use crate::emoji::{group_label, picker_rows, PickerRow};
use crate::state::chat::EmojiTarget;
use crate::theme::*;
use crate::ui;

const ROW: f32 = 36.;
pub(in crate::workspace) const WIDTH: f32 = 316.;
/// Offered for reactions before anything has been used.
const QUICK_REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "🎉", "👀", "😮"];

impl KoreroApp {
    pub(super) fn composer_emoji_picker(&self, disabled: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.chat.emoji_picker == Some(EmojiTarget::Composer) && !disabled;
        let app = cx.weak_entity();
        Popover::new("composer-emoji-popover",
            IconButton::new("composer-emoji", "smile").tooltip(t("emoji.unicodeCategory")).selected(open).disabled(disabled)
                .on_click(cx.listener(|app, _, _, cx| app.toggle_emoji_picker(EmojiTarget::Composer, cx))))
            .side(Side::AboveEnd)
            .width(px(WIDTH))
            .content(open.then(|| self.emoji_picker_panel(cx)))
            .on_close(move |_, cx| { let _ = app.update(cx, |app, cx| app.close_emoji_picker(cx)); })
    }

    /// Opens the picker for `target`, or closes it when it's already open for it.
    pub(crate) fn toggle_emoji_picker(&mut self, target: EmojiTarget, cx: &mut Context<Self>) {
        if self.chat.emoji_picker.as_ref() == Some(&target) {
            self.chat.emoji_picker = None;
        } else {
            let custom = self.room_view != RoomView::LiveContact && target != EmojiTarget::ChannelIcon;
            self.chat.emoji_picker = Some(target);
            self.chat.compose.sticker_picker = false;
            self.chat.compose.timestamp = None;
            if custom {
                let ids: Vec<_> = self.custom_emojis_of(korero_client::administration::EmojiKind::Emoji).into_iter().map(|emoji| emoji.id).collect();
                self.load_custom_images(ids.iter().map(String::as_str), cx);
            }
            self.form.remove(&TextField::EmojiSearch);
            self.chat.emoji_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        if self.active_field == Some(TextField::EmojiSearch) {
            self.active_field = None;
        }
        cx.notify();
    }

    pub(crate) fn close_emoji_picker(&mut self, cx: &mut Context<Self>) {
        if self.chat.emoji_picker.take().is_some() {
            if self.active_field == Some(TextField::EmojiSearch) {
                self.active_field = None;
            }
            cx.notify();
        }
    }

    fn pick_emoji(&mut self, emoji: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.chat.emoji_picker.clone() else { return };
        match target {
            EmojiTarget::Composer => {
                if let Some(composer) = self.message_editor() {
                    composer.update(cx, |composer, cx| composer.insert_text(emoji, cx));
                    window.focus(&composer.read(cx).focus_handle(cx), cx);
                }
                if self.active_field == Some(TextField::EmojiSearch) {
                    self.active_field = None;
                }
            }
            EmojiTarget::Reaction(id) => {
                let Some(message) = self.chat.room.as_ref().and_then(|room| room.messages.iter().find(|message| message.id == id)) else { return };
                let reacted = !message.reactions.iter().any(|reaction| reaction.emoji == emoji && reaction.me);
                let payload = json!({ "channelId": message.channel_id, "messageId": id, "emoji": emoji, "reacted": reacted });
                self.close_emoji_picker(cx);
                self.chat_action("message.react", payload, cx);
            }
            EmojiTarget::ChannelIcon => {
                self.close_emoji_picker(cx);
                self.set_channel_icon(emoji, cx);
            }
        }
        self.update_prefs(|prefs| prefs.push_recent_emoji(emoji), cx);
    }

    /// The picker's content, for a [`Popover`](crate::components::Popover).
    pub(in crate::workspace) fn emoji_picker_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let query = self.field_text(TextField::EmojiSearch);
        let searching = !query.trim().is_empty();
        let rows = Rc::new(picker_rows(&query));
        let headers: Vec<_> = rows.iter().enumerate()
            .filter_map(|(index, row)| match row { PickerRow::Header(group) => Some((index, *group)), _ => None })
            .collect();
        let mut recent: Vec<String> = self.prefs.recent_emoji.clone();
        if recent.is_empty() && matches!(self.chat.emoji_picker, Some(EmojiTarget::Reaction(_))) {
            recent = QUICK_REACTIONS.iter().map(|emoji| (*emoji).to_owned()).collect();
        }
        let grid_rows = rows.clone();
        let grid = uniform_list("emoji-grid", rows.len(), cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
            range.map(|index| app.emoji_picker_row(&grid_rows[index], index, cx)).collect::<Vec<_>>()
        }))
        .track_scroll(&self.chat.emoji_scroll)
        .flex_1()
        .min_h_0()
        .px(space::SM);

        let custom = (self.room_view != RoomView::LiveContact && self.chat.emoji_picker != Some(EmojiTarget::ChannelIcon))
            .then(|| self.custom_emoji_section(&query, cx)).flatten();
        div().flex().flex_col().h(px(400.))
            .child(div().p(space::SM).child(self.form_input(TextField::EmojiSearch, "emoji-search", t("native.chat.emojiPicker.searchEmoji"), cx)))
            .when_some(custom, |panel, custom| panel.child(custom))
            .when(!searching, |panel| panel.child(
                div().flex().justify_between().px(space::SM).pb(space::XS).border_b_1().border_color(border())
                    .children(headers.into_iter().map(|(index, group)| {
                        let first = crate::emoji::catalog().iter().find(|emoji| emoji.group() == group).map_or("", |emoji| emoji.as_str());
                        div().id(SharedString::from(format!("emoji-group-{index}"))).flex().items_center().justify_center()
                            .size(px(30.)).rounded(radius_md()).cursor_pointer().hover(|style| style.bg(control_hover()))
                            .tooltip(crate::components::Tooltip::text(group_label(group)))
                            .child(ui::emoji(first, 18.))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.chat.emoji_scroll.scroll_to_item(index, ScrollStrategy::Top);
                                cx.notify();
                            }))
                    })),
            ))
            .map(|panel| if rows.is_empty() {
                panel.child(div().flex().flex_1().items_center().justify_center().child(ui::hint_text(t("native.chat.emojiPicker.noEmojiFound"))))
            } else {
                panel.child(grid)
            })
            .when(!recent.is_empty(), |panel| panel.child(
                div().flex().flex_col().gap(space::XXS).px(space::SM).py(space::XS).border_t_1().border_color(border())
                    .child(div().text_size(text_caption()).text_color(muted_foreground()).child(t("emoji.recent")))
                    .child(div().flex().children(recent.into_iter().enumerate().map(|(index, emoji)| {
                        self.emoji_button(SharedString::from(format!("recent-emoji-{index}")), emoji, cx)
                    }))),
            ))
            .into_any_element()
    }

    fn emoji_picker_row(&self, row: &PickerRow, index: usize, cx: &mut Context<Self>) -> AnyElement {
        match row {
            PickerRow::Header(group) => div().h(px(ROW)).flex().items_end().pb(space::XS).px(space::XS)
                .text_size(text_caption()).font_weight(FontWeight::SEMIBOLD).text_color(muted_foreground())
                .child(group_label(*group)).into_any_element(),
            PickerRow::Emoji(list) => div().h(px(ROW)).flex()
                .children(list.iter().enumerate().map(|(column, emoji)| {
                    self.emoji_button(SharedString::from(format!("emoji-{index}-{column}")), emoji.as_str().to_owned(), cx)
                        .tooltip(crate::components::Tooltip::text(emoji.shortcode().map_or_else(|| emoji.name().to_owned(), |code| format!(":{code}:"))))
                }))
                .into_any_element(),
        }
    }

    fn emoji_button(&self, id: SharedString, emoji: String, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        div().id(id).flex().flex_none().items_center().justify_center().size(px(ROW)).rounded(radius_md())
            .cursor_pointer().hover(|style| style.bg(control_hover()))
            .child(ui::emoji(&emoji, 22.))
            .on_click(cx.listener(move |app, _, window, cx| app.pick_emoji(&emoji, window, cx)))
    }
}
