//! Channel chat presentation using the workspace's existing controls and theme.

use crate::i18n::{t, t_with};
use chrono::{DateTime, Local};
use gpui::{canvas, div, list, prelude::*, px, AnyElement, App, Context, ListState, Div, ExternalPaths, Focusable, FontWeight, HighlightStyle, MouseButton, SharedString, StyledText, Window};
use korero_client::chat::{Message, Preview, MAX_FILES};
use serde_json::json;

use crate::app::{KoreroApp, RoomView, TextField};
use crate::components::{Button, ContextMenu, IconButton, Popover, Side};
use crate::data::Channel;
use crate::rich_text::{BlockKind, Marks};
use crate::state::chat::{ChatPanel, EmojiTarget, PanelKind, RoomChat, MIN_SEARCH};
use crate::state::prefs::Density;
use crate::theme::{self, *};
use crate::ui;

use super::message_menu::MessageAction;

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
                    IconButton::new("chat-search", "search").tooltip(t("chat.view.search"))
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
                    .width(px(416.))
                    .on_close(close.clone()),
            ))
            .when(channel.message_pins, |row| row.child(
                Popover::new("chat-pins-popover",
                    IconButton::new("chat-pins", "pin").tooltip(t("chat.view.pinned"))
                        .selected(anchor == Some(PanelKind::Pins))
                        .on_click(cx.listener(|app, _, _, cx| app.toggle_chat_panel(PanelKind::Pins, cx))))
                    .content(pins)
                    .width(px(416.))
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
                t("native.chat.live.joinThisChannelToRead")
            } else {
                t("native.chat.live.chatIsUnavailableInThis")
            };
            return empty_chat(hint).into_any_element();
        };

        let serial = room.serial;
        let app = cx.weak_entity();
        let timeline = list(room.list.clone(), move |index, window, cx| {
            app.update(cx, |app, cx| app.live_chat_row(serial, index, window, cx))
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
            .when(!room.messages.is_empty() && (room.history_loading || room.history_error.is_some()), |body| {
                body.child(older_status(room.history_loading, room.history_error.clone(), "chat-older",
                    cx.listener(|app, _, _, cx| app.load_chat_history(cx))))
            })
            .map(|body| {
                if room.messages.is_empty() {
                    let hint = if room.history_loading || room.history_error.is_some() { "" } else { t("dm.conversation.empty") };
                    body.child(empty_chat(hint))
                } else {
                    body.child(timeline)
                }
            })
            .when(room.wants_older() && !room.messages.is_empty(), |body| body.child(load_older_near_top(room.list.clone(), {
                let app = cx.weak_entity();
                move |cx| {
                    let _ = app.update(cx, |app, cx| {
                        if app.chat.room.as_ref().is_some_and(|room| room.serial == serial && room.wants_older()) {
                            app.load_chat_history(cx);
                        }
                    });
                }
            })))
            .when_some(room.typing_label(), |body, label| body.child(div().flex_none().px(ui_gap()).text_size(text_caption())
                .text_color(muted_foreground()).child(label)))
            .when_some(room.error.clone(), |body, error| body.child(div().flex_none().px(ui_gap()).py(space::XS).child(ui::form_error(error))))
            .child(self.live_composer(channel, room, can_send, cx))
            .into_any_element()
    }

    fn live_chat_row(&mut self, serial: u64, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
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
        let author = div().truncate().font_weight(FontWeight::BOLD).child(name.clone());
        let member_menu = self.message_sender_menu(&message.sender_id, &name, cx);
        let meta = div().flex().items_baseline().gap(space::SM).min_w_0()
            .child(ContextMenu::new("message-sender-menu").min_w_0().child(author).menu(member_menu))
            .when(self.checks.contains("chat.timestamps"), |row| row.child(ui::hint_text(time).text_size(text_caption())))
            .when(message.pinned_at.is_some(), |row| row.child(div().flex().items_center().gap(space::XS)
                .text_size(text_caption()).text_color(accent()).child(ui::icon("pin", 12., accent())).child(t("chat.message.pinned"))));

        let app = cx.weak_entity();
        let on_mention: crate::rich_text::view::MentionHandler = std::rc::Rc::new(move |atom, window, cx| {
            if let crate::rich_text::Atom::Mention { kind, target, label } = atom.clone() {
                let _ = app.update(cx, |app, cx| app.insert_chat_mention(kind, target, label, window, cx));
            }
        });
        let text = (!message.text.is_empty() && message.sticker_id.is_none()).then(|| {
            let revision = message.edited_at.unwrap_or(message.created_at);
            let id = SharedString::from(format!("chat-selection-{serial}-{}-{revision}", message.id));
            let selection = window.use_keyed_state(id, cx, |_, _| Default::default());
            crate::rich_text::view::message(&message.text, message.html.as_deref(), self.prefs.clock.twenty_four())
                .selectable(selection).on_mention(on_mention)
        });
        let (emoji_ids, links) = text.as_ref().map_or_else(Default::default, |text| {
            (text.emoji_ids().map(str::to_owned).collect::<Vec<_>>(), text.web_links(super::compose::MAX_EMBEDS))
        });
        let reaction_ids: Vec<_> = message.reactions.iter()
            .filter_map(|reaction| crate::state::custom_emoji::custom_reaction(&reaction.emoji).map(str::to_owned)).collect();
        self.load_custom_images(emoji_ids.iter().chain(&reaction_ids).map(String::as_str), cx);
        let origin = self.focused_live().map(|server| server.saved.origin.clone());
        let embeds = origin.and_then(|origin| self.message_embeds(&origin, &message.id, &links, cx));
        let sticker = message.sticker_id.as_deref().map(|id| self.sticker_message(id, cx));
        let menu = self.chat_message_menu(serial, &message, text.as_ref().and_then(|text| text.selected_text(cx)), &name, cx);
        let body = div().flex().flex_col().flex_1().min_w_0().gap(space::XS)
            .when_some(message.reply_to.as_ref(), |body, reply| {
                let summary = preview_text(reply.text.as_deref().unwrap_or(""), reply.attachment_name.as_deref(), false);
                let label = if reply.missing { t("chat.message.replyMissing").into() }
                    else { format!("{} · {summary}", reply.sender_name.as_deref().unwrap_or(t("chat.message.reply"))) };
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
            .when_some(text, |body, text| body.child(div().w_full().min_w_0().child(text)))
            .when_some(sticker, |body, sticker| body.child(sticker))
            .when(message.edited_at.is_some(), |body| body.child(ui::hint_text(t("native.chat.live.edited")).text_size(text_caption())))
            .when(!message.attachments.is_empty(), |body| body.child(self.render_chat_attachments(&message, cx)))
            .when_some(embeds, |body, embeds| body.child(embeds))
            .when(!message.reactions.is_empty(), |body| body.child(
                self.message_reactions(&message, can_react, acting, cx)
            ));

        let actions = self.message_actions(&message).map(|action| {
            let id = message.id.clone();
            let button = IconButton::new(("message-action", action as usize), action.icon()).ghost().tooltip(action.label(&message))
                .disabled(action.disabled(acting))
                .on_click(cx.listener(move |app, _, window, cx| app.run_message_action(serial, &id, action, window, cx)));
            if action == MessageAction::React {
                let app = cx.weak_entity();
                Popover::new(SharedString::from(format!("react-{}", message.id)), button.selected(reacting))
                    .side(Side::AboveEnd)
                    .width(px(super::emoji_picker::WIDTH))
                    .content(reacting.then(|| self.emoji_picker_panel(cx)))
                    .on_close(move |_, cx| { let _ = app.update(cx, |app, cx| app.close_emoji_picker(cx)); })
                    .into_any_element()
            } else {
                button.into_any_element()
            }
        }).collect::<Vec<_>>();
        let has_actions = !actions.is_empty();
        let toolbar = div().absolute().top(px(2.)).right(ui_gap()).flex().items_center().gap(space::XS)
            .p(space::XS).rounded(radius_md()).border_1().border_color(border()).bg(theme::card())
            .when(!reacting, |actions| actions.invisible().group_hover("channel-message", |style| style.visible()))
            .children(actions);
        let row = div().group("channel-message").relative()
            .w_full().flex().items_start().gap(space::MD).px(ui_gap())
            .py(if compact || grouped { space::XS } else { space::SM })
            .hover(|style| style.bg(control_hover()))
            .when(mentioned, |row| row.bg(primary().opacity(0.10)).child(
                div().absolute().left_0().top_0().bottom_0().w(ACCENT_BAR).bg(primary()),
            ))
            .when(show_avatar, |row| {
                if grouped { row.child(div().w(px(avatar_size)).flex_none()) }
                else {
                    row.child(ContextMenu::new("message-avatar-menu").flex_none().menu(self.message_sender_menu(&message.sender_id, &name, cx))
                        .child(self.account_avatar(&name, Some(&message.sender_id), avatar_size, cx)))
                }
            })
            .child(body)
            .when(has_actions, |row| row.child(toolbar));
        ContextMenu::new(SharedString::from(message.id)).w_full().menu(menu).child(row).into_any_element()
    }

    fn message_reactions(&self, message: &Message, allowed: bool, busy: bool, cx: &mut Context<Self>) -> Div {
        let mut reactions = div().flex().flex_wrap().gap(space::XS);
        for (index, reaction) in message.reactions.iter().enumerate() {
            let (channel, id, emoji, add) = (message.channel_id.clone(), message.id.clone(), reaction.emoji.clone(), !reaction.me);
            reactions = reactions.child(
                Button::new(("reaction", index)).small().selected(reaction.me).disabled(!allowed || busy)
                    .tooltip(format!("{} {}", if add { t("native.chat.live.reactWith") } else { t("native.chat.live.remove") }, self.reaction_name(&reaction.emoji)))
                    .child(self.reaction_emoji(&reaction.emoji, 14.))
                    .child(reaction.count.to_string())
                    .on_click(cx.listener(move |app, _, _, cx| app.chat_action("message.react",
                        json!({ "channelId": channel, "messageId": id, "emoji": emoji, "reacted": add }), cx))),
            );
        }
        reactions
    }

    pub(crate) fn message_editor(&self) -> Option<gpui::Entity<crate::rich_text::RichEditor>> {
        if self.room_view == RoomView::LiveContact {
            self.direct.composer.as_ref().map(|room| room.editor.clone())
        } else {
            self.chat.room.as_ref().map(|room| room.composer.clone())
        }
    }

    pub(crate) fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.active_field, Some(TextField::ChatSearch | TextField::EmojiSearch)) {
            self.active_field = None;
        }
        self.selected_all = None;
        if let Some(composer) = self.message_editor() {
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
            t_with("chat.composer.placeholder", &[("name", &channel.name)])
        } else if room.history_loading && !room.ready() {
            t("native.chat.live.connectingToChat").into()
        } else {
            t("native.chat.live.youCantSendMessagesIn").into()
        };
        let composer = room.composer.clone();
        let suggestions = self.mention_suggestions(cx);
        let suggesting = suggestions.is_some();
        composer.update(cx, |composer, _| {
            composer.set_placeholder(placeholder);
            composer.set_disabled(disabled);
            composer.capture_navigation(suggesting);
        });
        let strip = if let Some(started) = self.chat.compose.memo.started {
            Some(super::composer::Strip::Recording(crate::state::chat::compose::memo::clock(started.elapsed())))
        } else if editing {
            Some(super::composer::Strip::Editing)
        } else {
            room.draft.reply.as_ref().map(|reply| super::composer::Strip::Reply { name: reply.sender.clone(), text: reply.text.clone() })
        };
        let recording = matches!(strip, Some(super::composer::Strip::Recording(_)));
        let strip = strip.map(|kind| super::composer::strip(kind, (!recording).then(|| {
            Button::new("cancel-compose-mode").icon("x").tooltip(if editing { t("chat.composer.cancelEditEsc") } else { t("chat.composer.cancelReplyEsc") })
                .disabled(room.sending).on_click(cx.listener(|app, _, _, cx| app.cancel_compose_mode(cx)))
        })));
        let has_files = if let Some((id, _)) = &room.draft.edit {
            room.messages.iter().any(|message| message.id == *id && !message.attachments.is_empty())
        } else {
            !room.draft.files.is_empty()
        };
        let formatting = formatting_toolbar(&composer, disabled, cx);

        // The order of `ChatComposer.svelte`'s actions.
        let has_stickers = !self.custom_emojis_of(korero_client::administration::EmojiKind::Sticker).is_empty();
        let memo = (!editing && self.chat_can_attach()).then(|| self.voice_memo_button(disabled, cx)).flatten();
        let actions = div().flex().items_center().gap(space::XS)
            .when(!editing, |row| row.child(IconButton::new("attach-chat-files", "paperclip").tooltip(t("chat.composer.attach"))
                .disabled(!can_attach).on_click(cx.listener(|app, _, window, cx| {
                    app.focus_composer(window, cx);
                    app.choose_chat_files(cx);
                }))))
            .child(self.composer_emoji_picker(disabled, cx))
            .when(!editing && has_stickers, |row| row.child(self.sticker_picker(disabled, cx)))
            .child(self.timestamp_picker(disabled, cx))
            .when_some(memo, |row, memo| row.child(memo))
            .child(IconButton::new("send-chat", if editing { "check" } else { "send" }).primary()
                .tooltip(if editing { t("native.chat.live.saveEditEnter") } else { t("native.chat.live.sendEnter") })
                .disabled(disabled || input.text().trim().is_empty() && !has_files)
                .on_click(cx.listener(|app, _, window, cx| {
                    app.send_chat_message(cx);
                    app.focus_composer(window, cx);
                })));

        let editor = super::composer::editor_area()
            .when(!disabled, |field| field.cursor_text().on_mouse_down(MouseButton::Left,
                cx.listener(|app, _, window, cx| app.focus_composer(window, cx))))
            .child(composer);
        div().flex_none().flex().flex_col().gap(space::SM).pt(space::SM)
            .when(!editing && !room.draft.files.is_empty(), |composer| composer.child(div().px(ui_gap()).child(self.chat_draft_files(room, cx))))
            .when_some(self.voice_memo_status(cx), |composer, status| composer.child(div().px(ui_gap()).child(status)))
            .when_some(suggestions, |composer, suggestions| composer.child(div().px(ui_gap()).child(suggestions)))
            .child(super::composer::card(strip, editor, formatting, actions, disabled))
    }

    /// Search, pinned messages or message context, shown in a popover under the header button,
    /// laid out as `ChatView.svelte`'s `.pins-popover`.
    fn chat_panel_popover(&self, panel: &ChatPanel, cx: &mut Context<Self>) -> AnyElement {
        let header = || div().flex().flex_none().items_center().gap(space::MD).px(space::XL).py(space::LG).border_b_1().border_color(border());
        let hint = |text: String| div().px(space::XL).py(px(24.)).text_center().text_color(muted_foreground()).child(text);
        let empty = |icon: &'static str, text: String| div().flex().flex_col().items_center().gap(space::MD).px(space::XL).py(px(24.))
            .text_center().text_color(muted_foreground())
            .child(ui::icon(icon, 32., muted_foreground())).child(text);
        let top = match panel.kind {
            PanelKind::Pins => header().child(ui::icon("pin", 18., foreground()))
                .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(t("chat.view.pinnedTitle"))),
            PanelKind::Search => {
                let name = self.chat_channel().map(|(_, channel)| channel.name.clone()).unwrap_or_default();
                header().child(ui::icon("search", 18., foreground()))
                    .child(self.form_input(TextField::ChatSearch, "search-channel-text", &t_with("chat.view.searchNamed", &[("name", &name)]), cx).flex_1().min_w_0())
            }
            PanelKind::Context => div().flex().items_center().gap(space::SM).px(space::SM).py(space::XS).border_b_1().border_color(border())
                .when(panel.previous.is_some(), |row| row.child(IconButton::new("chat-panel-back", "arrow-left").ghost().tooltip(t("common.back"))
                    .on_click(cx.listener(|app, _, _, cx| app.chat_panel_back(cx)))))
                .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(t("native.chat.live.messageContext"))),
        };
        let list = div().id("chat-panel-results").flex().flex_col().min_h_0().max_h(px(500.)).overflow_y_scroll().p(space::MD)
            .track_scroll(&panel.scroll)
            .when_some(panel.error.clone(), |list, error| list.child(div().px(space::XS).pb(space::MD).child(ui::form_error(error))));
        let list = match panel.kind {
            PanelKind::Context if panel.busy && panel.context.is_empty() => list.child(hint(t("chat.view.loading").into())),
            PanelKind::Context => list.gap(space::XXS).children(panel.context.iter().map(|message| self.context_row(message, panel, cx))),
            _ if !panel.results.is_empty() => {
                let more = if panel.kind == PanelKind::Search { t("chat.view.searchOlder") } else { t("chat.view.morePins") };
                list.child(div().flex().flex_col().gap(space::MD).children(panel.results.iter().map(|preview| self.panel_card(preview, panel, cx))))
                    .when(panel.has_more, |list| list.child(
                        Button::new("chat-panel-more").small().ghost().w_full().mt(space::MD)
                            .label(if panel.busy { t("chat.view.loading") } else { more }).disabled(panel.busy)
                            .on_click(cx.listener(|app, _, _, cx| app.load_chat_panel(true, cx))),
                    ))
            }
            PanelKind::Search if panel.busy => list.child(hint(t("chat.view.searching").into())),
            PanelKind::Search if panel.loaded => list.child(empty("search", t_with("chat.view.noMatches", &[("query", &panel.query)]))),
            PanelKind::Search => list.child(hint(if self.field_text(TextField::ChatSearch).trim().is_empty() {
                t("chat.view.searchHint").into()
            } else {
                t_with("native.chat.live.typeAtLeastCharactersTo", &[("MIN_SEARCH", &MIN_SEARCH)])
            })),
            _ if panel.busy => list.child(hint(t("chat.view.loadingPins").into())),
            _ if panel.loaded => list.child(empty("pin", t("chat.view.noPins").into())),
            _ => list,
        };
        div().flex().flex_col().max_h(px(576.)).child(top).child(list).into_any_element()
    }

    /// One search result or pinned message: author, date, text and the hover actions.
    fn panel_card(&self, preview: &Preview, panel: &ChatPanel, cx: &mut Context<Self>) -> impl IntoElement {
        let id = preview.id.clone();
        let group = SharedString::from(format!("panel-card-{id}"));
        let name = self.focused_snapshot().map(|snapshot| sender_name(snapshot, &preview.sender_id, preview.sender_name.as_deref()))
            .unwrap_or_else(|| t("native.chat.live.unknownSender").into());
        let twenty_four = self.prefs.clock.twenty_four();
        let (date, full) = DateTime::from_timestamp_millis(preview.created_at).map(|date| date.with_timezone(&Local))
            .map(|date| (
                format!("{}, {}", date.format("%-m/%-d/%Y"), chat_time(preview.created_at, twenty_four)),
                date.format(if twenty_four { "%-m/%-d/%Y, %H:%M:%S" } else { "%-m/%-d/%Y, %-I:%M:%S %p" }).to_string(),
            ))
            .unwrap_or_default();
        let body: Option<AnyElement> = (!preview.text.is_empty()).then(|| match panel.kind {
            PanelKind::Search => {
                let highlights = match_ranges(&preview.text, &panel.query).into_iter()
                    .map(|range| (range, HighlightStyle { background_color: Some(primary().opacity(0.3)), ..Default::default() }));
                StyledText::new(preview.text.clone()).with_highlights(highlights).into_any_element()
            }
            _ => message_text(&preview.text, None, twenty_four).into_any_element(),
        });
        let unpin = panel.kind == PanelKind::Pins && self.chat_channel().is_some_and(|(_, channel)| channel.can_pin_messages);
        let acting = self.chat.room.as_ref().is_some_and(|room| room.acting);
        div().id(SharedString::from(id.clone())).group(group.clone()).relative().flex().items_start().gap(px(10.))
            .px(space::LG).py(px(10.)).rounded(radius_md()).border_1().border_color(border()).bg(card())
            .hover(|style| style.bg(control_hover()))
            .child(self.account_avatar(&name, Some(&preview.sender_id), 32., cx))
            .child(div().flex().flex_col().flex_1().min_w_0()
                .child(div().flex().flex_wrap().items_baseline().gap_x(space::MD)
                    .child(div().font_weight(FontWeight::BOLD).child(name))
                    .child(div().id("time").text_size(text_small()).text_color(muted_foreground()).child(date)
                        .tooltip(crate::components::Tooltip::text(full))))
                .when_some(body, |column, body| column.child(div().w_full().text_size(text_small()).child(body)))
                .when_some(preview.attachment_name.clone(), |column, file| column.child(
                    div().flex().items_center().gap(space::XS).mt(space::XXS).text_size(text_small()).text_color(muted_foreground())
                        .child(ui::icon("paperclip", 14., muted_foreground())).child(div().truncate().child(file)),
                )))
            .child(div().absolute().top(space::SM).right(space::SM).flex().gap(space::XS).opacity(0.)
                .group_hover(group, |style| style.opacity(1.))
                .child(Button::new("jump").small().secondary().label(t("chat.view.jump")).on_click({
                    let id = id.clone();
                    cx.listener(move |app, _, _, cx| app.show_chat_message(id.clone(), cx))
                }))
                .when(unpin, |actions| actions.child(
                    IconButton::new("unpin", "x").small().secondary().w(sizes::CONTROL_SMALL).px(px(0.)).tooltip(t("chat.message.unpin")).disabled(acting)
                        .on_click(cx.listener(move |app, _, _, cx| {
                            let Some((_, channel)) = app.chat_channel() else { return };
                            let payload = json!({ "channelId": channel.id, "messageId": id, "pinned": false });
                            app.chat_action("message.pin", payload, cx);
                        })),
                )))
    }

    fn context_row(&self, message: &Message, panel: &ChatPanel, cx: &mut Context<Self>) -> impl IntoElement {
        let time = chat_time(message.created_at, self.prefs.clock.twenty_four());
        let name = message.sender_name.as_deref().unwrap_or(t("native.chat.live.unknownSender"));
        div().id(SharedString::from(message.id.clone())).p(space::SM).rounded(radius_md()).text_size(text_small())
            .when(panel.selected.as_deref() == Some(message.id.as_str()), |row| row.bg(primary().opacity(0.14)))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{name} · {time}")))
            .child(message_text(&message.text, message.html.as_deref(), self.prefs.clock.twenty_four()))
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

/// How many rows from the top of a timeline the next older page starts loading.
const OLDER_THRESHOLD: usize = 5;

/// Calls `load` after any frame that shows a timeline's first few rows, like the sentinel in
/// `OlderMessages.svelte`. It checks after the list lays out, so the position is current, and
/// short pages keep loading until the timeline fills its viewport.
pub(super) fn load_older_near_top(list: ListState, load: impl FnOnce(&mut App) + 'static) -> impl IntoElement {
    canvas(move |_, _, cx| {
        if list.item_count() > 0 && list.logical_scroll_top().item_ix < OLDER_THRESHOLD {
            cx.defer(load);
        }
    }, |_, _, _, _| {}).absolute().size_0()
}

/// The older-history status over a timeline: "Loading…" while a page loads, or the error and
/// a retry button once one fails.
pub(super) fn older_status(loading: bool, error: Option<String>, id: &'static str,
    retry: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> Div {
    div().flex_none().flex().flex_col().items_center().gap(space::XS).py(space::XS).px(ui_gap())
        .when(loading, |bar| bar.child(ui::hint_text(t("chat.view.loading")).text_size(text_caption())))
        .when_some(error.filter(|_| !loading), |bar, error| bar.child(ui::form_error(error))
            .child(Button::new(id).small().label(t("dm.conversation.retryHistory")).on_click(retry)))
}

fn empty_chat(hint: &str) -> Div {
    div().flex().flex_1().min_h_0().items_center().justify_center().p(ui_gap())
        .child(ui::hint_text(hint.to_owned()).text_center())
}

pub(super) fn sender_name(snapshot: &korero_client::Snapshot, id: &str, stored: Option<&str>) -> String {
    if id == snapshot.account.id {
        return snapshot.account.display_name.clone();
    }
    snapshot.presence.iter().find(|presence| presence.account_id == id)
        .map(|presence| presence.display_name.as_str()).or(stored).unwrap_or(t("native.chat.live.unknownSender")).to_owned()
}

pub(super) fn preview_text(text: &str, attachment: Option<&str>, sticker: bool) -> String {
    if !text.is_empty() {
        text.chars().take(120).map(|ch| if ch == '\n' { ' ' } else { ch }).collect()
    } else if sticker {
        t("chat.sticker").into()
    } else {
        attachment.unwrap_or(t("native.chat.live.message")).into()
    }
}

/// Byte ranges of each case-insensitive `query` match in `text`, as `search-highlight.ts`.
fn match_ranges(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let needle = query.trim().to_lowercase();
    let haystack = text.to_lowercase();
    // Lowercasing can change byte lengths in a few scripts, which would misalign the ranges.
    if needle.is_empty() || haystack.len() != text.len() {
        return Vec::new();
    }
    let mut position = 0;
    let mut ranges = Vec::new();
    while let Some(found) = haystack[position..].find(&needle) {
        let start = position + found;
        position = start + needle.len();
        if text.is_char_boundary(start) && text.is_char_boundary(position) {
            ranges.push(start..position);
        }
    }
    ranges
}

pub(super) fn chat_time(timestamp: i64, twenty_four: bool) -> String {
    DateTime::from_timestamp_millis(timestamp).map(|date| date.with_timezone(&Local).format(
        if twenty_four { "%H:%M" } else { "%-I:%M %p" },
    ).to_string()).unwrap_or_default()
}

fn message_text(text: &str, html: Option<&str>, twenty_four: bool) -> Div {
    div().w_full().min_w_0().child(crate::rich_text::view::message(text, html, twenty_four))
}

#[derive(Clone, Copy)]
enum Format {
    Mark(Marks),
    Block(BlockKind),
}

/// The formatting toolbar, as in `rich-editor-extensions.ts`: icon, label translation key and format.
const FORMATS: [(&str, &str, Format); 9] = [
    ("bold", "native.chat.formatting.bold", Format::Mark(Marks::BOLD)),
    ("italic", "native.chat.formatting.italic", Format::Mark(Marks::ITALIC)),
    ("underline", "native.chat.formatting.underline", Format::Mark(Marks::UNDERLINE)),
    ("strikethrough", "native.chat.formatting.strikethrough", Format::Mark(Marks::STRIKE)),
    ("code", "native.chat.formatting.inlineCode", Format::Mark(Marks::CODE)),
    ("square-code", "chat.formatting.codeBlock", Format::Block(BlockKind::CodeBlock)),
    ("quote", "chat.formatting.quote", Format::Block(BlockKind::Quote)),
    ("list", "chat.formatting.bulletedList", Format::Block(BlockKind::Bullet)),
    ("list-ordered", "chat.formatting.numberedList", Format::Block(BlockKind::Ordered)),
];

pub(super) fn formatting_toolbar(composer: &gpui::Entity<crate::rich_text::RichEditor>, disabled: bool, cx: &mut Context<KoreroApp>) -> Div {
    let (marks, block) = composer.read(cx).active_formats();
    let mut formatting = div().flex().flex_wrap().items_center().gap(space::XXS);
    for (index, (icon, label, format)) in FORMATS.into_iter().enumerate() {
        let active = match format {
            Format::Mark(mark) => marks.contains(mark),
            Format::Block(kind) => block == kind,
        };
        let composer = composer.clone();
        formatting = formatting.child(
            IconButton::new(("format", index), icon).ghost().size(crate::components::Size::Small).w(px(30.))
                .selected(active).disabled(disabled).tooltip(t(label))
                .on_click(move |_, window, cx| {
                    composer.update(cx, |composer, cx| match format {
                        Format::Mark(mark) => composer.toggle_mark(mark, cx),
                        Format::Block(kind) => composer.toggle_block(kind, cx),
                    });
                    window.focus(&composer.read(cx).focus_handle(cx), cx);
                }),
        );
    }

    formatting
}

#[cfg(test)]
mod tests {
    use super::match_ranges;

    #[test]
    fn match_ranges_finds_every_case_insensitive_match() {
        assert_eq!(match_ranges("AFK and afk", "afk"), vec![0..3, 8..11]);
        assert!(match_ranges("hello", " ").is_empty());
        assert!(match_ranges("İstanbul", "ist").is_empty());
    }
}
