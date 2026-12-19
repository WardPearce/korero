//! The room pane: `ChatView.svelte`, `ChatMessage.svelte`, `ChatComposer.svelte` and
//! `ContactConversation.svelte`.

pub(super) mod emoji_picker;
mod compose;
mod composer;
mod live;
mod direct;
mod lightbox;
mod media;
mod message_menu;

use crate::i18n::{t, t_with};
use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, IntoElement, Window};

use crate::app::{KoreroApp, Modal, RoomView};
use crate::components::{ContextMenu, IconButton, Menu, MenuItem};
use crate::data::{Message, CONTACTS};
use crate::theme::{self, *};
use crate::ui::{self, Size, Variant};

impl KoreroApp {
    pub fn render_room(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body: AnyElement = match self.room_view {
            RoomView::Chat => self.chat_view(window, cx).into_any_element(),
            RoomView::ServerSettings if self.live.is_some() => self.live_server_settings(cx).into_any_element(),
            RoomView::ServerSettings => self.demo_server_settings(cx).into_any_element(),
            RoomView::ChannelSettings(_) if self.live.is_some() => self.live_channel_settings(cx).into_any_element(),
            RoomView::ChannelSettings(id) if id < self.channels.len() => self.demo_channel_settings(id, cx).into_any_element(),
            RoomView::ChannelSettings(_) => self.empty_room().into_any_element(),
            RoomView::Contact(index) => self.contact_conversation(index, cx).into_any_element(),
            RoomView::LiveContact => self.live_contact_conversation(cx).into_any_element(),
        };
        div().flex().flex_col().flex_1().min_w_0().h_full().child(body)
    }

    fn chat_view(&mut self, _window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if !self.server_connected() {
            return self.no_server_room(cx).into_any_element();
        }
        let id = self.selected_channel;
        let Some(channel) = self.channels.get(id).cloned() else {
            return self.empty_room().into_any_element();
        };
        let in_room = self.voice_channel == Some(id);
        let live = self.live.is_some();

        let join = if in_room {
            ui::button_with("leave-voice", Variant::Outline, Some("phone-off"), t("native.chat.leaveVoice")).on_click(cx.listener(|this, _, _, cx| this.leave_voice(cx)))
        } else {
            ui::button_with("join-voice", Variant::Outline, Some("headphones"), t("native.chat.joinVoice")).on_click(cx.listener(move |this, _, _, cx| this.join_voice(id, None, cx)))
        };

        let header = ui::workspace_header()
            .child(ui::heading_icon("message-circle"))
            .child(
                ui::header_title(Some(t("native.chat.channelChat")), channel.name.clone()).child(
                    div().truncate().text_size(text_small()).text_color(muted_foreground()).child(channel.description.clone()),
                ),
            )
            .when(live, |header| header.child(self.chat_header_actions(cx)))
            .when(!live, |header| header.child(ui::icon_button("chat-search", "search")).child(ui::icon_button("chat-pins", "pin")))
            .when(self.can_edit_channel(id), |header| header.child(
                crate::components::IconButton::new("chat-edit", "pencil").tooltip(t("native.chat.editChannel"))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_channel_settings(id, cx))),
            ))
            .child(join);

        let motd_text = if live {
            self.focused_snapshot().and_then(|snapshot| snapshot.motd.as_ref()).cloned().unwrap_or_default()
        } else {
            "Welcome to Kōrero Dev! Be kind, keep voice channels on-topic, and check #Staff for moderation questions.".into()
        };
        let motd = div()
            .flex()
            .flex_col()
            .flex_none()
            .mx(px(8.))
            .mt(px(8.))
            .rounded(radius_md())
            .border_1()
            .border_color(border())
            .bg(theme::card())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .text_size(text_small())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(ui::icon("megaphone", 15., accent()))
                    .child(div().flex_1().child(t("server.motd.label")))
                    .when(!live, |row| row.child(ui::icon("chevron-down", 16., muted_foreground()))),
            )
            .child(
                div()
                    .px(px(12.))
                    .pb(px(10.))
                    .text_size(text_small())
                    .child(crate::emoji::rich_text(&motd_text, 16.)),
            );

        if live {
            let content = div().relative().flex().flex_col().size_full()
                .child(header)
                .when(!motd_text.is_empty(), |room| room.child(motd));
            #[cfg(feature = "screen-share")]
            let content = content.when(in_room, |room| room.children(self.camera_strip(cx)).children(self.screen_viewer(_window, cx)));
            return div()
                .relative()
                .overflow_hidden()
                .size_full()
                .child(content.child(self.live_chat(&channel, cx)))
                .into_any_element();
        }

        let log = self.demo_message_log(false, cx);
        let composer = composer(&t_with("chat.composer.placeholder", &[("name", &channel.name)]), true);

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(motd)
            .child(log)
            .child(div().px(ui_gap()).h(px(20.)).text_size(text_caption()).text_color(muted_foreground()).child("Tama Wiremu is typing…"))
            .child(composer)
            .into_any_element()
    }

    /// The room pane when the focused server has no channel to show.
    fn empty_room(&self) -> Div {
        div()
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .child(ui::logo(140.))
            .child(ui::hint_text(if self.live.as_ref().is_some_and(|l| l.servers.is_empty()) {
                t("native.chat.connectToServerToGet")
            } else {
                t("native.chat.selectChannel")
            }))
    }

    /// `ChatView.svelte` while offline: the chat header, a prompt to connect and a disabled composer.
    fn no_server_room(&self, cx: &mut Context<Self>) -> Div {
        let header = ui::workspace_header()
            .child(ui::heading_icon("message-circle"))
            .child(ui::header_title(Some(t("native.chat.channelChat")), t("chat.view.chats")));
        let empty = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .p(ui_gap())
            .text_center()
            .child(ui::icon("message-circle", 23., primary()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(div().font_weight(FontWeight::BOLD).child(t("chat.view.noServer")))
                    .child(div().text_color(muted_foreground()).child(t("chat.view.noServerHint"))),
            )
            .child(
                ui::button("room-connect", Variant::Outline, Size::Default)
                    .child(t("connect.title"))
                    .on_click(cx.listener(|this, _, _, cx| this.open_connect(None, cx))),
            );
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(empty)
            .child(composer(t("chat.composer.joinChannel"), false))
    }

    fn contact_conversation(&mut self, index: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let contact = &CONTACTS[index];
        let blocked = contact.blocked != self.toggled_blocks.contains(&index);
        let actions = self.contact_menu(index, blocked, cx);
        let tools = div().flex().flex_none().items_center().gap(space::SM)
            .children(self.contact_poke_button(contact.name, contact.online, blocked, cx))
            .child(IconButton::new("dm-safety", "lock-keyhole").tooltip(t("dm.conversation.safetyCode"))
                .on_click(cx.listener(|this, _, _, cx| this.open_modal(Modal::SafetyCode, cx))))
            .child(ContextMenu::new("demo-dm-actions").open_on_click(true).menu(actions)
                .child(IconButton::new("dm-actions-open", "ellipsis").tooltip(t("native.chat.conversationActions"))));
        let status = if blocked {
            Some(t_with("dm.contacts.blockedHint", &[("name", &contact.name)]))
        } else if !contact.online {
            Some(t("dm.conversation.offlineQueued").into())
        } else {
            None
        };

        div().flex().flex_col().size_full()
            .child(self.direct_header(contact.name, tools, cx))
            .when(blocked, |body| body.child(div().flex_1()))
            .when(!blocked, |body| body.child(self.demo_message_log(true, cx)))
            .when_some(status, |body, status| body.child(ui::hint_text(status).px(ui_gap()).py(space::XS)))
            .child(div().flex_none().min_h(text_small() * 1.5))
            .child(composer(t("chat.composer.directPlaceholder"), !blocked))
    }

    fn demo_message_log(&self, direct: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let messages = if direct { &self.direct_messages } else { &self.messages };
        let rows = messages.iter().enumerate().map(|(index, message)| {
            let grouped = index > 0 && messages[index - 1].author == message.author && message.reply_to.is_none() && !message.pinned;
            let menu = Menu::new()
                .when(!message.text.trim().is_empty(), |menu| menu.item(message_menu::copy_text(t("chat.message.copyText"), message.text)))
                .when(!direct || message.author == "Ward", |menu| menu.separator()
                    .item(MenuItem::new(t("chat.message.delete"), cx.listener(move |app, _, _, cx| {
                        app.open_modal(Modal::DeleteDemoMessage { index, direct }, cx);
                    })).icon("trash-2").destructive()));
            ContextMenu::new(("demo-message", index)).child(chat_message(message, grouped)).menu(menu)
        });
        div()
            .id(if direct { "dm-log" } else { "chat-log" })
            .flex().flex_col().flex_1().min_h_0().overflow_y_scroll()
            .when(!direct, |log| log.py(px(8.)).child(div().flex().justify_center().py(px(8.)).child(
                ui::button("older", Variant::Ghost, Size::Small).text_color(muted_foreground()).child(t("dm.conversation.loadOlder")),
            )))
            .children(rows)
    }
}

fn chat_message(message: &Message, grouped: bool) -> Div {
    let mut row = div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(ui_gap())
        .py(px(if grouped { 2. } else { 7. }))
        .hover(|s| s.bg(control_hover()));

    if message.mentions_me {
        row = row.bg(primary().opacity(0.09)).child(
            div().absolute().left_0().top_0().bottom_0().w(ACCENT_BAR).bg(primary().opacity(0.7)),
        );
    }

    if let Some((name, text)) = message.reply_to {
        row = row.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .pl(px(42.))
                .min_w_0()
                .text_size(text_small())
                .text_color(muted_foreground())
                .child(ui::icon("corner-up-left", 13., muted_foreground()))
                .child(ui::avatar(name, 16., false, false))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(foreground()).child(name))
                .child(div().truncate().text_color(foreground().opacity(0.7)).child(text)),
        );
    }

    let meta = div()
        .flex()
        .items_baseline()
        .gap(px(8.))
        .child(div().font_weight(FontWeight::BOLD).child(message.author))
        .when(message.pinned, |this| {
            this.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(accent())
                    .child(ui::icon("pin", 11., accent()))
                    .child(t("chat.message.pinned")),
            )
        })
        .child(div().text_size(text_caption()).text_color(muted_foreground()).child(message.time));

    let mut content = div().flex().flex_col().flex_1().min_w_0();
    if !grouped {
        content = content.child(meta);
    }
    content = content.child(div().child(message.text));

    if let Some(file) = message.attachment {
        content = content.child(
            div()
                .mt(px(6.))
                .flex()
                .flex_col()
                .w(px(320.))
                .rounded(radius_lg())
                .border_1()
                .border_color(border())
                .bg(theme::card())
                .overflow_hidden()
                .child(
                    div()
                        .h(px(150.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme::mix(primary(), 0.12, card()))
                        .child(ui::icon("image", 40., muted_foreground())),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(10.))
                        .py(px(6.))
                        .text_size(text_small())
                        .child(ui::icon("paperclip", 14., muted_foreground()))
                        .child(div().flex_1().truncate().child(file))
                        .child(ui::icon("download", 14., muted_foreground())),
                ),
        );
    }

    if !message.reactions.is_empty() {
        content = content.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(4.))
                .mt(px(4.))
                .children(message.reactions.iter().map(|reaction| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .h(px(26.))
                        .px(px(7.))
                        .rounded_full()
                        .border_1()
                        .text_size(text_small())
                        .cursor_pointer()
                        .map(|this| {
                            if reaction.mine {
                                this.border_color(primary().opacity(0.6)).bg(primary().opacity(0.16)).text_color(primary())
                            } else {
                                this.border_color(border()).bg(theme::card()).hover(|s| s.bg(control_hover()))
                            }
                        })
                        .child(ui::emoji(reaction.emoji, 14.))
                        .child(reaction.count.to_string())
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(26.))
                        .px(px(7.))
                        .rounded_full()
                        .border_1()
                        .border_color(border())
                        .bg(theme::card())
                        .child(ui::icon("smile-plus", 14., muted_foreground())),
                ),
        );
    }

    let avatar_column = if grouped {
        div().w(px(32.)).flex_none().into_any_element()
    } else {
        ui::avatar(message.author, 32., false, false).into_any_element()
    };

    row.child(div().flex().items_start().gap(px(10.)).child(avatar_column).child(content))
}

/// The demo composer: the live composer's card (`ChatComposer.svelte`), without an editor.
pub fn composer(placeholder: &str, enabled: bool) -> impl IntoElement {
    let format = |icon: &'static str| div().flex().items_center().justify_center().size(px(28.)).rounded(radius_md())
        .child(ui::icon(icon, 15., muted_foreground()));
    let action = |id: &'static str, name: &'static str| ui::icon_button(id, name).when(!enabled, |this| this.opacity(0.5));
    div().flex_none().pt(px(8.)).child(composer::card(
        None,
        composer::editor_area().text_color(muted_foreground()).child(placeholder.to_owned()),
        div().flex().gap(px(2.)).children(
            ["bold", "italic", "underline", "strikethrough", "code", "square-code", "quote", "list", "list-ordered"].map(format),
        ),
        div().flex().items_center().gap(px(4.))
            .child(action("compose-attach", "paperclip"))
            .child(action("compose-emoji", "smile"))
            .child(ui::button("compose-send", Variant::Default, Size::Icon).opacity(0.5)
                .child(ui::icon("send", 17., primary_foreground()))),
        !enabled,
    ))
}
