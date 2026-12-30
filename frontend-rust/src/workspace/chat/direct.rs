//! The live contact conversation and per-server route menu.

use crate::i18n::{t, t_with};
use gpui::{div, list, prelude::*, px, AnyElement, Context, Div, ExternalPaths, Focusable, FontWeight, SharedString, Window};

use crate::app::{KoreroApp, RoomView};
use crate::components::{Button, ContextMenu, IconButton, Menu, MenuItem};
use crate::state::direct::{Address, PokeRef, TimelineKey};
use crate::state::prefs::Density;
use crate::theme::{self, *};
use crate::ui;

use super::live::{chat_time, formatting_toolbar};

impl KoreroApp {
    pub(super) fn direct_header(&self, name: impl Into<SharedString>, tools: Div, cx: &mut Context<Self>) -> Div {
        ui::workspace_header()
            .child(IconButton::new("dm-back", "arrow-left").tooltip(t("native.chat.direct.backToServer"))
                .on_click(cx.listener(|app, _, _, cx| app.show_room(RoomView::Chat, cx))))
            .child(div().flex_1().min_w_0().truncate().text_size(text_heading()).child(name.into()))
            .child(tools)
    }

    pub(super) fn live_contact_conversation(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(active) = self.direct.active.clone() else { return self.empty_room() };
        let Some(contact) = self.contact(&active) else { return self.empty_room() };
        let primary_route = self.primary_direct_route(&active);
        let destinations = self.direct_destinations(&active);
        let count = self.contact_addresses(&active).len();
        let block_target = active.clone();
        let blocked = contact.blocked;
        let actions = Menu::new().item(MenuItem::new(if blocked { t("native.chat.direct.unblock") } else { t("native.chat.direct.block") },
            cx.listener(move |app, _, _, cx| app.block_direct_contact(&block_target, !blocked, cx))).icon("ban"));
        let tools = div().flex().flex_none().items_center().gap(space::SM)
            .when_some(primary_route, |tools, address| {
                let safety = self.direct_safety(&address);
                let verified = safety.is_some_and(|(_, verified)| verified);
                tools.children(self.direct_poke_button(&address, &contact.name, cx))
                    .child(IconButton::new("dm-safety", "lock-keyhole")
                        .tooltip(if verified { t("native.chat.direct.safetyCodeVerified") } else { t("dm.conversation.safetyCode") })
                        .when(verified, |button| button.icon_color(success()))
                        .disabled(safety.is_none())
                        .on_click(cx.listener(move |app, _, _, cx| app.show_direct_safety(address.clone(), cx))))
            })
            .when(count > 1, |tools| tools.child(self.direct_route_menu(&active, destinations.first(), cx)))
            .child(ContextMenu::new("dm-actions").open_on_click(true).menu(actions)
                .child(IconButton::new("dm-actions-open", "ellipsis").tooltip(t("native.chat.direct.conversationActions"))));
        let header = self.direct_header(contact.name.clone(), tools, cx);

        let local_history = self.sync_direct_rows(&active);
        let Some(room) = &self.direct.composer else { return div().flex().flex_col().size_full().child(header) };
        let app = cx.weak_entity();
        let timeline = list(room.list.clone(), move |index, window, cx| {
            app.update(cx, |app, cx| app.live_direct_row(index, window, cx)).unwrap_or_else(|_| div().into_any_element())
        }).flex_1().min_h_0().min_w_0();
        let (older, busy, history_error) = self.direct_history_status(&active);
        let status = if blocked {
            Some(t_with("dm.contacts.blockedHint", &[("name", &contact.name)]))
        } else if let Some(error) = self.direct_peer_status(&active) {
            Some(error)
        } else if destinations.is_empty() {
            Some(t("native.chat.direct.noConnectedServerCanDeliver").into())
        } else if destinations.first().is_some_and(|destination| !self.peer_online(destination)) {
            Some(t("dm.conversation.offlineQueued").into())
        } else {
            None
        };
        let history_target = active.clone();
        let body = div().id("direct-chat").flex().flex_col().size_full()
            .when(self.direct_file_limit().is_some(), |body| body.on_drop(cx.listener(|app, paths: &ExternalPaths, _, cx| {
                app.add_direct_paths(paths.paths().to_vec(), cx);
            })))
            .child(header)
            .when(busy || history_error.is_some(), |body| {
                body.child(super::live::older_status(busy, history_error.clone(), "direct-older", cx.listener(move |app, _, _, cx| {
                    app.older_direct(&history_target, cx);
                    cx.notify();
                })))
            })
            .when(room.rows.is_empty(), |body| body.child(div().flex_1().flex().flex_col().items_center().justify_center().gap(space::MD)
                .when(!busy, |empty| empty.child(ui::icon("lock-keyhole", 23., info())).child(ui::hint_text(t("dm.conversation.empty"))))))
            .when(!room.rows.is_empty(), |body| body.child(timeline))
            .when(!room.rows.is_empty() && (local_history || older && !busy && history_error.is_none()), |body| {
                let app = cx.weak_entity();
                let target = active.clone();
                body.child(super::live::load_older_near_top(room.list.clone(), move |cx| {
                    let _ = app.update(cx, |app, cx| {
                        if app.direct.active.as_ref() != Some(&target) { return }
                        if app.sync_direct_rows(&target) {
                            if let Some(room) = &mut app.direct.composer { room.limit += 50; }
                        } else {
                            let (older, busy, error) = app.direct_history_status(&target);
                            if !older || busy || error.is_some() { return }
                            if let Some(room) = &mut app.direct.composer { room.limit += 50; }
                            app.older_direct(&target, cx);
                        }
                        cx.notify();
                    });
                }))
            })
            .when_some(self.direct.error.clone(), |body, error| body.child(div().px(ui_gap()).child(ui::form_error(error))))
            .when_some(status, |body, status| body.child(ui::hint_text(status).px(ui_gap()).py(space::XS)))
            .child(div().flex_none().min_h(text_small() * 1.5).px(ui_gap())
                .when(self.direct_typing(&active), |row| row.child(ui::hint_text(t_with("chat.typing.one", &[("name", &contact.name)])).truncate())))
            .child(self.live_direct_composer(&active, cx));
        div().size_full().child(body)
    }

    fn direct_route_menu(&self, active: &Address, destination: Option<&Address>, cx: &mut Context<Self>) -> impl IntoElement {
        let mut menu = Menu::new();
        for (route, online, available) in self.direct_routes(active) {
            let name = self.direct_server_name(&route.origin);
            let status = if Some(&route) == destination { t("native.chat.direct.deliveryRoute") }
                else if available && online { t("chat.mentionCard.online") }
                else if available { t("native.chat.direct.queuesMessages") }
                else { t("native.chat.direct.unavailable") };
            let available = self.direct_safety(&route).is_some();
            menu = menu.item(MenuItem::new(format!("{name} · {status}"),
                cx.listener(move |app, _, _, cx| app.show_direct_safety(route.clone(), cx)))
                .icon("shield-check").disabled(!available));
        }
        ContextMenu::new("dm-routes").open_on_click(true).menu(menu)
            .child(IconButton::new("dm-route-button", "cable").tooltip(t("native.chat.direct.contactRoutes")))
    }

    fn live_direct_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(room) = &self.direct.composer else { return div().into_any_element() };
        let Some((address, key)) = room.rows.get(index).cloned() else { return div().into_any_element() };
        let reference = match key {
            TimelineKey::Poke(reference) => return self.direct_poke_row(&address, &reference),
            TimelineKey::Message(reference) => reference,
        };
        let (address, reference) = (&address, &reference);
        let Some(entry) = self.direct_entry(address, reference).cloned() else { return div().into_any_element() };
        let own = reference.sender_id == address.owner;
        let name = if own { self.account_name().to_string() }
            else { self.contact(address).map_or_else(|| t("native.chat.direct.contact").into(), |contact| contact.name) };
        let can_edit = self.direct_editable(address, &entry);
        let compact = self.prefs.density == Density::Compact;
        let grouped = self.checks.contains("chat.group") && index.checked_sub(1).and_then(|previous| room.rows.get(previous))
            .and_then(|(route, key)| match key {
                TimelineKey::Message(previous) if route == address && previous.sender_id == reference.sender_id => {
                    self.direct_entry(route, previous)
                }
                _ => None,
            })
            .is_some_and(|previous| entry.created_at.saturating_sub(previous.created_at) < 5 * 60 * 1000);
        let show_avatar = self.checks.contains("chat.avatars");
        let time = chat_time(entry.created_at, self.prefs.clock.twenty_four());
        let size = if compact { 24. } else { 32. };

        let selection = window.use_keyed_state(SharedString::from(format!("dm-{}-{}-{}", address.origin, reference.id, entry.edited_at.unwrap_or_default())), cx, |_, _| Default::default());
        let text = crate::rich_text::view::message(&entry.content.text, entry.content.html.as_deref(), self.prefs.clock.twenty_four()).selectable(selection);
        let copy = text.selected_text(cx).unwrap_or_else(|| entry.content.text.clone());
        let mut menu = Menu::new().when(!copy.is_empty(), |menu| {
            menu.item(MenuItem::new(t("native.chat.direct.copyMessage"), cx.listener(move |_, _, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
            })).icon("copy"))
        });
        if can_edit {
            let (edit_address, edit) = (address.clone(), entry.clone());
            let (delete_address, delete) = (address.clone(), entry.clone());
            menu = menu.when(entry.content.sticker_id.is_none(), |menu| menu.item(MenuItem::new(t("common.edit"), cx.listener(move |app, _, window, cx| {
                app.direct_edit(edit_address.clone(), edit.clone(), cx);
                if let Some(room) = &app.direct.composer { window.focus(&room.editor.read(cx).focus_handle(cx), cx); }
            })).icon("pencil")))
                .item(MenuItem::new(t("common.delete"), cx.listener(move |app, _, _, cx| app.confirm_direct_delete(delete_address.clone(), delete.clone(), cx)))
                    .icon("trash-2").destructive());
        }

        let files: Vec<_> = (0..entry.content.attachments.len()).filter_map(|index| self.direct_attachment(address, &entry, index)).collect();
        let attachments = (!files.is_empty()).then(|| self.render_attachments(files, cx));
        let row_id = format!("dm-{}-{}-{}-{}", address.origin, address.owner, reference.sender_id, reference.id);
        let embeds = if self.direct_snapshot(address).is_some() {
            let links = text.web_links(super::compose::MAX_EMBEDS);
            self.message_embeds(&address.origin, &row_id, &links, cx)
        } else {
            None
        };
        ContextMenu::new(SharedString::from(row_id)).menu(menu)
            .flex().gap(if compact { space::SM } else { space::CONTROL_X }).w_full().px(ui_gap())
            .py(if compact { ui_gap() * 0.2 } else { ui_gap() * 0.55 })
            .when(grouped, |row| row.pt(px(0.)))
            .when(show_avatar, |row| row.child(div().w(px(size)).flex_none().when(!grouped, |row| row.child(ui::avatar(&name, size, false, false)))))
            .child(div().flex_1().min_w_0().flex().flex_col().text_size(text_small())
                .when(!grouped, |row| row.child(div().flex().items_baseline().gap(space::SM)
                    .child(div().font_weight(FontWeight::BOLD).child(name))
                    .when(self.checks.contains("chat.timestamps"), |row| row.child(ui::hint_text(time).text_size(text_caption())))
                    .when(self.contact_addresses(address).len() > 1, |row| row.child(ui::hint_text(self.direct_server_name(&address.origin)).text_size(text_caption())))))
                .when(!entry.content.text.is_empty(), |row| row.child(text))
                .when(entry.content.sticker_id.is_some() && entry.content.text.is_empty(), |row| row.child(ui::hint_text(t("chat.sticker"))))
                .when(entry.edited_at.is_some(), |row| row.child(ui::hint_text(t("native.chat.direct.edited"))))
                .children(embeds)
                .children(attachments))
            .into_any_element()
    }

    fn direct_poke_row(&self, address: &Address, reference: &PokeRef) -> AnyElement {
        let Some(poke) = self.direct_poke(address, reference) else { return div().into_any_element() };
        let name = self.contact(address).map_or_else(|| t("native.chat.direct.contact").into(), |contact| contact.name);
        let label = if reference.sent { t_with("dm.conversation.youPoked", &[("name", &name)]) } else { t_with("dm.conversation.pokedYou", &[("name", &name)]) };
        let text = match &poke.message {
            Some(message) => format!("{label}: “{message}”"),
            None => label,
        };
        let twenty_four = self.prefs.clock.twenty_four();
        div().w_full().flex().items_start().gap(space::SM).px(ui_gap()).py(space::SM)
            .text_size(text_small()).text_color(muted_foreground())
            .child(ui::icon("bell-ring", 14., info()).flex_none().mt(space::XXS))
            .child(div().flex_1().min_w_0().child(crate::rich_text::view::message(&text, None, twenty_four)))
            .child(div().flex_none().child(chat_time(poke.created_at, twenty_four)))
            .into_any_element()
    }

    fn live_direct_composer(&self, active: &Address, cx: &mut Context<Self>) -> Div {
        let Some(room) = &self.direct.composer else { return div() };
        let enabled = self.direct_composer_enabled(active);
        let editing = room.editing.is_some();
        let can_attach = self.direct_file_limit().is_some();
        let editor = room.editor.clone();
        editor.update(cx, |editor, _| {
            editor.set_disabled(!enabled);
        });
        let empty = editor.read(cx).doc().text().trim().is_empty()
            && room.editing.as_ref().map_or(room.files.is_empty(), |(_, entry)| entry.content.attachments.is_empty());
        let strip = editing.then(|| super::composer::strip(super::composer::Strip::Editing, Some(
            Button::new("cancel-direct-edit").icon("x").tooltip(t("chat.composer.cancelEditEsc")).disabled(room.sending)
                .on_click(cx.listener(|app, _, _, cx| app.cancel_direct_edit(cx))),
        )));
        let actions = div().flex().items_center().gap(space::XS)
            .when(!editing, |row| row.child(IconButton::new("attach-direct", "paperclip").tooltip(t("native.chat.direct.attachEncryptedFiles"))
                .disabled(!can_attach).on_click(cx.listener(|app, _, _, cx| app.choose_direct_files(cx)))))
            .child(self.composer_emoji_picker(!enabled, cx))
            .child(self.timestamp_picker(!enabled, cx))
            .child(IconButton::new("send-direct", if editing { "check" } else { "send" }).primary()
                .tooltip(if editing { t("native.chat.direct.saveEditEnter") } else { t("native.chat.direct.sendEnter") })
                .disabled(!enabled || empty).on_click(cx.listener(|app, _, _, cx| app.send_direct(cx))));
        let field = editor.clone();
        let area = super::composer::editor_area()
            .when(enabled, |area| area.cursor_text().on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                window.focus(&field.read(cx).focus_handle(cx), cx);
            }))
            .child(editor.clone());
        div().flex().flex_col().gap(space::SM).flex_none().pt(space::SM)
            .when(!editing && !room.files.is_empty(), |body| body.child(div().flex().flex_wrap().gap(space::SM).px(ui_gap())
                .children(room.files.iter().enumerate().map(|(index, file)| {
                    div().flex().items_center().gap(space::SM).max_w_full().pl(space::MD).rounded(radius_md()).border_1().border_color(border()).bg(theme::card())
                        .child(ui::icon("paperclip", 14., muted_foreground()))
                        .child(div().min_w_0().max_w(px(190.)).truncate().text_size(text_small()).child(file.name.clone()))
                        .child(IconButton::new(("remove-direct-file", index), "x").ghost().tooltip(t("chat.composer.removeAttachment")).disabled(room.sending)
                            .on_click(cx.listener(move |app, _, _, cx| app.drop_direct_file(index, cx))))
                }))))
            .child(super::composer::card(strip, area, formatting_toolbar(&editor, !enabled, cx), actions, !enabled))
    }
}
