//! Channel chat presentation using the workspace's existing controls and theme.

use chrono::{DateTime, Local};
use gpui::{div, list, prelude::*, px, AnyElement, Context, Div, ExternalPaths, Focusable, FontWeight, MouseButton, SharedString, Window};
use korero_client::chat::{Message, MAX_FILES};
use serde_json::json;

use crate::app::{KoreroApp, Modal, TextField};
use crate::components::{Button, IconButton, Popover, Side};
use crate::data::Channel;
use crate::rich_text::{BlockKind, Marks};
use crate::state::chat::{ChatPanel, EmojiTarget, PanelKind, ReplyDraft, RoomChat};
use crate::state::prefs::Density;
use crate::theme::{self, *};
use crate::ui;

impl KoreroApp {
    pub(super) fn chat_header_actions(&self, cx: &mut Context<Self>) -> Div {
        let Some(room) = &self.chat.room else { return div() };
        let Some((_, channel)) = self.chat_channel() else { return div() };
        let anchor = self.chat_panel_anchor();
        let mut content = |kind: PanelKind| (anchor == Some(kind)).then(|| room.panel.as_ref())
            .flatten().map(|panel| self.chat_panel_popover(panel, cx));
        let (search, pins) = (content(PanelKind::Search), content(PanelKind::Pins));
        let app = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut gpui::App| {
            let _ = app.update(cx, |app, cx| app.close_chat_panel(cx));
        };
        div().flex().gap(space::SM)
            .when(channel.message_search, |row| row.child(
                Popover::new("chat-search-popover",
                    IconButton::new("chat-search", "search").tooltip("Search messages")
                        .selected(anchor == Some(PanelKind::Search))
                        .on_click(cx.listener(|app, _, window, cx| {
                            app.toggle_chat_panel(PanelKind::Search, cx);
                            if app.chat.room.as_ref().and_then(|room| room.panel.as_ref()).is_some() {
                                app.active_field = Some(TextField::ChatSearch);
                                app.selected_all = None;
                                window.focus(&app.focus, cx);
                            }
                        })))
                    .content(search)
                    .on_close(close.clone()),
            ))
            .when(channel.message_pins, |row| row.child(
                Popover::new("chat-pins-popover",
                    IconButton::new("chat-pins", "pin").tooltip("Pinned messages")
                        .selected(anchor == Some(PanelKind::Pins))
                        .on_click(cx.listener(|app, _, _, cx| app.toggle_chat_panel(PanelKind::Pins, cx))))
                    .content(pins)
                    .on_close(close),
            ))
    }

    /// Which header button the open panel hangs from: its own, or for message context the
    /// button it was opened from (search when opened from the timeline). `None` when the
    /// channel has neither button, and the panel shows inline instead.
    fn chat_panel_anchor(&self) -> Option<PanelKind> {
        let panel = self.chat.room.as_ref()?.panel.as_ref()?;
        let (_, channel) = self.chat_channel()?;
        let wanted = match panel.kind {
            PanelKind::Context => panel.previous.as_ref().map_or(PanelKind::Search, |previous| previous.kind),
            kind => kind,
        };
        match wanted {
            PanelKind::Search if channel.message_search => Some(PanelKind::Search),
            PanelKind::Pins if channel.message_pins => Some(PanelKind::Pins),
            _ if channel.message_search => Some(PanelKind::Search),
            _ if channel.message_pins => Some(PanelKind::Pins),
            _ => None,
        }
    }

    pub(super) fn live_chat(&mut self, channel: &Channel, cx: &mut Context<Self>) -> AnyElement {
        let Some(room) = &self.chat.room else {
            let hint = if channel.password && self.voice_channel != Some(self.selected_channel) {
                "Join this channel to read and send messages."
            } else {
                "Chat is unavailable in this channel."
            };
            return empty_chat(hint).into_any_element();
        };

        let serial = room.serial;
        let app = cx.weak_entity();
        let timeline = list(room.list.clone(), move |index, _, cx| {
            app.update(cx, |app, cx| app.live_chat_row(serial, index, cx))
                .unwrap_or_else(|_| div().into_any_element())
        }).flex_1().min_h_0().min_w_0().py(space::SM);

        let can_send = self.chat_can_send();
        let can_drop = self.chat_can_attach() && room.draft.edit.is_none() && !room.sending;
        div().id("live-channel-chat").flex().flex_col().flex_1().min_h_0().min_w_0()
            .when(can_drop, |body| body.on_drop(cx.listener(move |app, paths: &ExternalPaths, _, cx| {
                if app.chat.room.as_ref().is_some_and(|room| room.serial == serial) {
                    app.add_chat_paths(paths.paths().to_vec(), cx);
                }
            })))
            .when_some(room.panel.as_ref().filter(|_| self.chat_panel_anchor().is_none()), |body, panel| {
                body.child(div().flex_none().bg(theme::card()).border_b_1().border_color(border()).child(self.chat_panel_popover(panel, cx)))
            })
            .when(room.can_load_older() || room.history_error.is_some() || room.history_loading, |body| {
                let label = if room.history_loading {
                    "Loading messages…"
                } else if room.history_error.is_some() {
                    "Retry history"
                } else {
                    "Load older messages"
                };
                body.child(
                    div().flex_none().flex().flex_col().items_center().gap(space::XS).py(space::SM).px(ui_gap())
                        .when_some(room.history_error.clone(), |bar, error| bar.child(ui::form_error(error)))
                        .child(Button::new("chat-older").small().ghost().label(label)
                            .disabled(room.history_loading)
                            .on_click(cx.listener(|app, _, _, cx| app.load_chat_history(cx)))),
                )
            })
            .map(|body| {
                if room.messages.is_empty() {
                    let hint = if room.history_loading || room.history_error.is_some() { "" } else { "No messages yet." };
                    body.child(empty_chat(hint))
                } else {
                    body.child(timeline)
                }
            })
            .when_some(room.typing_label(), |body, label| body.child(div().flex_none().px(ui_gap()).text_size(text_caption())
                .text_color(muted_foreground()).child(label)))
            .when_some(room.error.clone(), |body, error| body.child(div().flex_none().px(ui_gap()).py(space::XS).child(ui::form_error(error))))
            .child(self.live_composer(channel, room, can_send, cx))
            .into_any_element()
    }

    fn live_chat_row(&mut self, serial: u64, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(room) = self.chat.room.as_ref().filter(|room| room.serial == serial) else { return div().into_any_element() };
        let Some(message) = room.messages.get(index).cloned() else { return div().into_any_element() };
        let Some((snapshot, channel)) = self.chat_channel() else { return div().into_any_element() };
        let own = message.sender_id == snapshot.account.id;
        let compact = self.prefs.density == Density::Compact;
        let show_avatar = self.checks.contains("chat.avatars");
        let grouped = self.checks.contains("chat.group") && message.reply_to.is_none() && message.pinned_at.is_none()
            && index.checked_sub(1).and_then(|index| room.messages.get(index)).is_some_and(|previous| {
                previous.sender_id == message.sender_id && message.created_at.saturating_sub(previous.created_at) < 5 * 60 * 1000
            });
        let can_reply = self.chat_can_send() && !room.sending;
        let can_edit = can_reply && own && message.sticker_id.is_none();
        let can_delete = own || channel.can_delete_messages;
        let can_pin = channel.can_pin_messages;
        let can_react = channel.message_reactions;
        let reacting = self.chat.emoji_picker == Some(EmojiTarget::Reaction(message.id.clone()));
        let acting = room.acting;
        let name = sender_name(snapshot, &message.sender_id, message.sender_name.as_deref());
        let mentioned = !own && (message.mentions.accounts.contains(&snapshot.account.id)
            || message.mentions.roles.iter().any(|role| {
                role == &snapshot.account.role || snapshot.me().is_some_and(|me| me.roles.contains(role))
            }));
        let time = chat_time(message.created_at, self.prefs.clock.twenty_four());
        let avatar_size = if compact { 24. } else { 32. };
        let meta = div().flex().items_baseline().gap(space::SM).min_w_0()
            .child(div().truncate().font_weight(FontWeight::BOLD).child(name.clone()))
            .when(self.checks.contains("chat.timestamps"), |row| row.child(ui::hint_text(time).text_size(text_caption())))
            .when(message.pinned_at.is_some(), |row| row.child(div().flex().items_center().gap(space::XS)
                .text_size(text_caption()).text_color(accent()).child(ui::icon("pin", 12., accent())).child("Pinned")));

        let body = div().flex().flex_col().flex_1().min_w_0().gap(space::XS)
            .when_some(message.reply_to.as_ref(), |body, reply| {
                let summary = preview_text(reply.text.as_deref().unwrap_or(""), reply.attachment_name.as_deref(), false);
                let label = if reply.missing { "Original message unavailable".into() }
                    else { format!("{} · {summary}", reply.sender_name.as_deref().unwrap_or("Reply")) };
                let id = reply.id.clone();
                body.child(
                    div().id("open-reply").flex().items_center().gap(space::SM).min_w_0()
                        .text_size(text_small()).text_color(muted_foreground())
                        .when(!reply.missing, |row| row.cursor_pointer().hover(|style| style.text_color(primary()))
                            .on_click(cx.listener(move |app, _, _, cx| app.show_chat_message(id.clone(), cx))))
                        .child(ui::icon("corner-up-left", 13., muted_foreground()))
                        .child(div().truncate().child(label)),
                )
            })
            .when(!grouped, |body| body.child(meta))
            .when(!message.text.is_empty(), |body| body.child(message_text(&message.text, message.html.as_deref())))
            .when(message.sticker_id.is_some(), |body| body.child(ui::hint_text("Sticker")))
            .when(message.edited_at.is_some(), |body| body.child(ui::hint_text("Edited").text_size(text_caption())))
            .when(!message.attachments.is_empty(), |body| body.child(self.render_chat_attachments(&message, cx)))
            .when(!message.reactions.is_empty(), |body| body.child(
                self.message_reactions(&message, can_react, acting, cx)
            ));

        let actions = div().absolute().top(px(2.)).right(ui_gap()).flex().items_center().gap(space::XS)
            .p(space::XS).rounded(radius_md()).border_1().border_color(border()).bg(theme::card())
            .when(!reacting, |actions| actions.invisible().group_hover("channel-message", |style| style.visible()))
            .when(can_reply, |actions| {
                let reply_id = message.id.clone();
                let summary = preview_text(&message.text, message.attachments.first().map(|file| file.name.as_str()), message.sticker_id.is_some());
                let sender = name.clone();
                actions.child(
                    IconButton::new("message-reply", "corner-up-left").ghost().tooltip("Reply").on_click(
                        cx.listener(move |app, _, window, cx| {
                            if let Some(room) = app.chat.room.as_mut().filter(|room| !room.sending) {
                                if room.draft.edit.is_some() {
                                    app.cancel_compose_mode(cx);
                                }
                                if let Some(room) = &mut app.chat.room {
                                    room.draft.reply = Some(ReplyDraft { id: reply_id.clone(), sender: sender.clone(), text: summary.clone() });
                                }
                                app.focus_composer(window, cx);
                            }
                        }),
                    ),
                )
            })
            .when(can_react, |actions| {
                let id = message.id.clone();
                let app = cx.weak_entity();
                actions.child(
                    Popover::new(SharedString::from(format!("react-{}", message.id)),
                        IconButton::new("message-react", "smile-plus").ghost().tooltip("Add reaction").selected(reacting)
                            .on_click(cx.listener(move |app, _, _, cx| app.toggle_emoji_picker(EmojiTarget::Reaction(id.clone()), cx))))
                        .side(Side::AboveEnd)
                        .width(px(super::emoji_picker::WIDTH))
                        .content(reacting.then(|| self.emoji_picker_panel(cx)))
                        .on_close(move |_, cx| { let _ = app.update(cx, |app, cx| app.close_emoji_picker(cx)); }),
                )
            })
            .when(can_edit, |actions| {
                let id = message.id.clone();
                actions.child(IconButton::new("message-edit", "pencil").ghost().tooltip("Edit message")
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.edit_chat_message(&id, cx);
                        app.focus_composer(window, cx);
                    })))
            })
            .when(can_pin, |actions| {
                let (id, channel, pinned) = (message.id.clone(), message.channel_id.clone(), message.pinned_at.is_some());
                actions.child(IconButton::new("message-pin", "pin").ghost().disabled(acting)
                    .tooltip(if pinned { "Unpin message" } else { "Pin message" })
                    .on_click(cx.listener(move |app, _, _, cx| app.chat_action("message.pin",
                        json!({ "channelId": channel, "messageId": id, "pinned": !pinned }), cx))))
            })
            .when(can_delete, |actions| {
                let id = message.id.clone();
                actions.child(IconButton::new("message-delete", "trash-2").ghost().disabled(acting).tooltip("Delete message")
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(room) = &mut app.chat.room {
                            room.delete = Some(id.clone());
                            room.error = None;
                            app.active_field = None;
                            app.open_modal(Modal::DeleteMessage, cx);
                        }
                    })))
            });
        div().id(SharedString::from(message.id)).group("channel-message").relative()
            .w_full().flex().items_start().gap(space::MD).px(ui_gap())
            .py(if compact || grouped { space::XS } else { space::SM })
            .hover(|style| style.bg(control_hover()))
            .when(mentioned, |row| row.bg(primary().opacity(0.10)).child(
                div().absolute().left_0().top_0().bottom_0().w(ACCENT_BAR).bg(primary()),
            ))
            .when(show_avatar, |row| {
                if grouped { row.child(div().w(px(avatar_size)).flex_none()) }
                else { row.child(ui::avatar(&name, avatar_size, false, false)) }
            })
            .child(body)
            .when(can_reply || can_react || can_edit || can_pin || can_delete, |row| row.child(actions))
            .into_any_element()
    }

    fn message_reactions(&self, message: &Message, allowed: bool, busy: bool, cx: &mut Context<Self>) -> Div {
        let mut reactions = div().flex().flex_wrap().gap(space::XS);
        for (index, reaction) in message.reactions.iter().enumerate() {
            let (channel, id, emoji, add) = (message.channel_id.clone(), message.id.clone(), reaction.emoji.clone(), !reaction.me);
            reactions = reactions.child(
                Button::new(("reaction", index)).small().selected(reaction.me).disabled(!allowed || busy)
                    .tooltip(format!("{} {}", if add { "React with" } else { "Remove" }, reaction.emoji))
                    .child(if reaction.emoji.starts_with("custom:") { ui::icon("smile", 14., muted_foreground()).into_any_element() }
                        else { ui::emoji(&reaction.emoji, 14.) })
                    .child(reaction.count.to_string())
                    .on_click(cx.listener(move |app, _, _, cx| app.chat_action("message.react",
                        json!({ "channelId": channel, "messageId": id, "emoji": emoji, "reacted": add }), cx))),
            );
        }
        reactions
    }

    fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.active_field, Some(TextField::ChatSearch | TextField::EmojiSearch)) {
            self.active_field = None;
        }
        self.selected_all = None;
        if let Some(room) = &self.chat.room {
            let composer = room.composer.clone();
            window.focus(&composer.read(cx).focus_handle(cx), cx);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn live_composer(&self, channel: &Channel, room: &RoomChat, can_send: bool, cx: &mut Context<Self>) -> Div {
        let editing = room.draft.edit.is_some();
        let input = room.draft.input();
        let disabled = !can_send || room.sending;
        let can_attach = self.chat_can_attach() && !disabled && !editing && room.draft.files.len() < MAX_FILES;
        let placeholder = if can_send {
            format!("Message #{}", channel.name)
        } else if room.history_loading && !room.ready() {
            "Connecting to chat…".into()
        } else {
            "You can’t send messages in this channel.".into()
        };
        let composer = room.composer.clone();
        composer.update(cx, |composer, _| {
            composer.set_placeholder(placeholder);
            composer.set_disabled(disabled);
        });
        let (focused, (marks, block)) = {
            let composer = composer.read(cx);
            (composer.focused(), composer.active_formats())
        };
        let hint = if editing {
            Some("Editing message".into())
        } else {
            room.draft.reply.as_ref().map(|reply| format!("Replying to {} · {}", reply.sender, reply.text))
        };
        let has_files = if let Some((id, _)) = &room.draft.edit {
            room.messages.iter().any(|message| message.id == *id && !message.attachments.is_empty())
        } else {
            !room.draft.files.is_empty()
        };
        let picking = self.chat.emoji_picker == Some(EmojiTarget::Composer);
        let app = cx.weak_entity();

        let mut formatting = div().flex().flex_wrap().items_center().gap(space::XXS);
        for (index, (icon, label, format)) in FORMATS.into_iter().enumerate() {
            let active = match format {
                Format::Mark(mark) => marks.contains(mark),
                Format::Block(kind) => block == kind,
            };
            let composer = composer.clone();
            formatting = formatting.child(
                IconButton::new(("format", index), icon).ghost().size(crate::components::Size::Small).w(px(30.))
                    .selected(active).disabled(disabled).tooltip(label)
                    .on_click(move |_, window, cx| {
                        composer.update(cx, |composer, cx| match format {
                            Format::Mark(mark) => composer.toggle_mark(mark, cx),
                            Format::Block(kind) => composer.toggle_block(kind, cx),
                        });
                        window.focus(&composer.read(cx).focus_handle(cx), cx);
                    }),
            );
        }

        let actions = div().flex().items_center().gap(space::XS)
            .when(!editing, |row| row.child(IconButton::new("attach-chat-files", "paperclip").tooltip("Attach files")
                .disabled(!can_attach).on_click(cx.listener(|app, _, window, cx| {
                    app.focus_composer(window, cx);
                    app.choose_chat_files(cx);
                }))))
            .child(
                Popover::new("composer-emoji-popover",
                    IconButton::new("composer-emoji", "smile").tooltip("Emoji").selected(picking).disabled(disabled)
                        .on_click(cx.listener(|app, _, _, cx| app.toggle_emoji_picker(EmojiTarget::Composer, cx))))
                    .side(Side::AboveEnd)
                    .width(px(super::emoji_picker::WIDTH))
                    .content((picking && !disabled).then(|| self.emoji_picker_panel(cx)))
                    .on_close(move |_, cx| { let _ = app.update(cx, |app, cx| app.close_emoji_picker(cx)); }),
            )
            .child(IconButton::new("send-chat", if editing { "check" } else { "send" }).primary()
                .tooltip(if editing { "Save edit (Enter)" } else { "Send (Enter)" })
                .disabled(disabled || input.text().trim().is_empty() && !has_files)
                .on_click(cx.listener(|app, _, window, cx| {
                    app.send_chat_message(cx);
                    app.focus_composer(window, cx);
                })));

        div().flex_none().flex().flex_col().gap(space::SM).px(ui_gap()).pb(ui_gap()).pt(space::SM)
            .when_some(hint, |composer, hint| composer.child(
                div().flex().items_center().gap(space::XS).rounded(radius_md()).bg(theme::card()).pl(space::MD)
                    .child(div().flex_1().truncate().text_size(text_small()).text_color(muted_foreground()).child(hint))
                    .child(IconButton::new("cancel-compose-mode", "x").ghost().tooltip("Cancel (Esc)")
                        .disabled(room.sending).on_click(cx.listener(|app, _, _, cx| app.cancel_compose_mode(cx)))),
            ))
            .when(!editing && !room.draft.files.is_empty(), |composer| composer.child(self.chat_draft_files(room, cx)))
            .child(
                div().id("channel-composer").flex().flex_col().min_w_0().rounded(radius_lg()).border_1()
                    .border_color(if focused { primary() } else { theme::input() })
                    .bg(theme::field())
                    .when(disabled, |card| card.opacity(0.75))
                    .child(
                        div().min_h(control_height()).px(space::CONTROL_X).py(space::SM)
                            .when(!disabled, |field| field.cursor_text().on_mouse_down(MouseButton::Left,
                                cx.listener(|app, _, window, cx| app.focus_composer(window, cx))))
                            .child(composer),
                    )
                    .child(div().flex().items_center().justify_between().gap(space::SM).p(space::XS)
                        .border_t_1().border_color(border())
                        .child(formatting)
                        .child(actions)),
            )
    }

    /// Search, pinned messages or message context, shown in a popover under the header button.
    fn chat_panel_popover(&self, panel: &ChatPanel, cx: &mut Context<Self>) -> AnyElement {
        let header = |icon: &'static str, title: &'static str| div().flex().items_center().gap(space::MD).px(space::LG).py(space::MD)
            .border_b_1().border_color(border()).font_weight(FontWeight::SEMIBOLD)
            .child(ui::icon(icon, 16., muted_foreground())).child(title);
        let empty = |icon: Option<&'static str>, text: String| div().flex().flex_col().items_center().gap(space::MD).px(space::LG).py(px(24.))
            .when_some(icon, |body, icon| body.child(ui::icon(icon, 28., muted_foreground())))
            .child(ui::hint_text(text).text_center());
        let top = match panel.kind {
            PanelKind::Pins => header("pin", "Pinned Messages"),
            PanelKind::Search => {
                let name = self.chat_channel().map(|(_, channel)| channel.name.clone()).unwrap_or_default();
                div().flex().items_center().gap(space::MD).px(space::LG).py(space::MD).border_b_1().border_color(border())
                    .child(ui::icon("search", 16., muted_foreground()))
                    .child(self.form_input(TextField::ChatSearch, "search-channel-text", &format!("Search {name}"), cx).flex_1())
            }
            PanelKind::Context => div().flex().items_center().gap(space::SM).px(space::SM).py(space::XS).border_b_1().border_color(border())
                .when(panel.previous.is_some(), |row| row.child(IconButton::new("chat-panel-back", "arrow-left").ghost().tooltip("Back")
                    .on_click(cx.listener(|app, _, _, cx| app.chat_panel_back(cx)))))
                .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child("Message context")),
        };
        let body: AnyElement = if let Some(error) = panel.error.clone() {
            div().p(space::LG).child(ui::form_error(error)).into_any_element()
        } else if panel.busy && panel.results.is_empty() && panel.context.is_empty() {
            empty(None, if panel.kind == PanelKind::Search { "Searching…".into() } else { "Loading…".into() }).into_any_element()
        } else if panel.kind == PanelKind::Pins && panel.results.is_empty() {
            empty(Some("pin"), "This channel doesn’t have any pinned messages… yet.".into()).into_any_element()
        } else if panel.kind == PanelKind::Search && panel.results.is_empty() {
            let text = if panel.query.is_empty() { "Search this channel’s stored messages.".into() } else { format!("No messages match “{}”.", panel.query) };
            empty(None, text).into_any_element()
        } else {
            div().id("chat-panel-results").flex().flex_col().gap(space::XXS).p(space::XS).max_h(px(380.)).overflow_y_scroll()
                .track_scroll(&panel.scroll)
                .children(panel.results.iter().map(|preview| {
                    let id = preview.id.clone();
                    let name = self.focused_snapshot().map(|snapshot| sender_name(snapshot, &preview.sender_id, preview.sender_name.as_deref()))
                        .unwrap_or_else(|| "Unknown sender".into());
                    let text = preview_text(&preview.text, preview.attachment_name.as_deref(), preview.sticker_id.is_some());
                    let time = chat_time(preview.created_at, self.prefs.clock.twenty_four());
                    div().id(SharedString::from(id.clone())).flex().items_start().gap(space::MD).p(space::SM)
                        .rounded(radius_md()).hover(|style| style.bg(control_hover())).cursor_pointer()
                        .child(ui::avatar(&name, 28., false, false))
                        .child(div().flex().flex_col().flex_1().min_w_0()
                            .child(div().flex().items_baseline().gap(space::SM)
                                .child(div().truncate().text_size(text_small()).font_weight(FontWeight::SEMIBOLD).child(name))
                                .child(ui::hint_text(time).text_size(text_caption())))
                            .child(div().text_size(text_small()).line_clamp(2).child(text)))
                        .on_click(cx.listener(move |app, _, _, cx| app.show_chat_message(id.clone(), cx)))
                }))
                .children(panel.context.iter().map(|message| self.context_row(message, panel, cx)))
                .when(panel.has_more, |body| body.child(
                    div().flex().justify_center().py(space::XS).child(
                        Button::new("chat-panel-more").small().ghost().label(if panel.busy { "Loading…" } else { "Load more" }).disabled(panel.busy)
                            .on_click(cx.listener(|app, _, _, cx| app.load_chat_panel(true, cx)))),
                ))
                .into_any_element()
        };
        div().flex().flex_col().child(top).child(body).into_any_element()
    }

    fn context_row(&self, message: &Message, panel: &ChatPanel, cx: &mut Context<Self>) -> impl IntoElement {
        let time = chat_time(message.created_at, self.prefs.clock.twenty_four());
        let name = message.sender_name.as_deref().unwrap_or("Unknown sender");
        div().id(SharedString::from(message.id.clone())).p(space::SM).rounded(radius_md()).text_size(text_small())
            .when(panel.selected.as_deref() == Some(message.id.as_str()), |row| row.bg(primary().opacity(0.14)))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{name} · {time}")))
            .child(message_text(&message.text, message.html.as_deref()))
            .children(message.attachments.iter().cloned().enumerate().map(|(index, info)| {
                let file = crate::state::chat::AttachmentRef::new(message.id.clone(), index, info);
                Button::new(("context-file", index)).small().icon("paperclip").label(file.info.name.clone())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if file.kind() == crate::state::chat::MediaKind::File { app.save_chat_attachment(file.clone(), cx); }
                        else { app.open_chat_viewer(file.clone(), cx); }
                    }))
            }))
    }
}

fn empty_chat(hint: &str) -> Div {
    div().flex().flex_1().min_h_0().items_center().justify_center().p(ui_gap())
        .child(ui::hint_text(hint.to_owned()).text_center())
}

fn sender_name(snapshot: &korero_client::Snapshot, id: &str, stored: Option<&str>) -> String {
    if id == snapshot.account.id {
        return snapshot.account.display_name.clone();
    }
    snapshot.presence.iter().find(|presence| presence.account_id == id)
        .map(|presence| presence.display_name.as_str()).or(stored).unwrap_or("Unknown sender").to_owned()
}

fn preview_text(text: &str, attachment: Option<&str>, sticker: bool) -> String {
    if !text.is_empty() {
        text.chars().take(120).map(|ch| if ch == '\n' { ' ' } else { ch }).collect()
    } else if sticker {
        "Sticker".into()
    } else {
        attachment.unwrap_or("Message").into()
    }
}

fn chat_time(timestamp: i64, twenty_four: bool) -> String {
    DateTime::from_timestamp_millis(timestamp).map(|date| date.with_timezone(&Local).format(
        if twenty_four { "%H:%M" } else { "%-I:%M %p" },
    ).to_string()).unwrap_or_default()
}

fn message_text(text: &str, html: Option<&str>) -> Div {
    div().w_full().min_w_0().child(crate::rich_text::view::message(text, html))
}

#[derive(Clone, Copy)]
enum Format {
    Mark(Marks),
    Block(BlockKind),
}

/// The formatting toolbar, as in `rich-editor-extensions.ts`.
const FORMATS: [(&str, &str, Format); 9] = [
    ("bold", "Bold (Ctrl+B)", Format::Mark(Marks::BOLD)),
    ("italic", "Italic (Ctrl+I)", Format::Mark(Marks::ITALIC)),
    ("underline", "Underline (Ctrl+U)", Format::Mark(Marks::UNDERLINE)),
    ("strikethrough", "Strikethrough (Ctrl+Shift+X)", Format::Mark(Marks::STRIKE)),
    ("code", "Inline code (Ctrl+E)", Format::Mark(Marks::CODE)),
    ("square-code", "Code block", Format::Block(BlockKind::CodeBlock)),
    ("quote", "Quote", Format::Block(BlockKind::Quote)),
    ("list", "Bulleted list", Format::Block(BlockKind::Bullet)),
    ("list-ordered", "Numbered list", Format::Block(BlockKind::Ordered)),
];
