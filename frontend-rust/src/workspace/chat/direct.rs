//! The live contact conversation and per-server route menu.

use gpui::{div, list, prelude::*, px, AnyElement, Context, Div, ExternalPaths, Focusable, FontWeight, SharedString, Window};

use crate::app::{KoreroApp, RoomView};
use crate::components::{Button, ContextMenu, IconButton, Menu, MenuItem};
use crate::state::chat::MediaKind;
use crate::state::direct::Address;
use crate::state::prefs::Density;
use crate::theme::{self, *};
use crate::ui;

use super::live::{chat_time, formatting_toolbar};

impl KoreroApp {
    pub(super) fn live_contact_conversation(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(active) = self.direct.active.clone() else { return self.empty_room() };
        let Some(contact) = self.contact(&active) else { return self.empty_room() };
        let primary_route = self.primary_direct_route(&active);
        let destinations = self.direct_destinations(&active);
        let count = self.contact_addresses(&active).len();
        let block_target = active.clone();
        let blocked = contact.blocked;
        let actions = Menu::new().item(MenuItem::new(if blocked { "Unblock" } else { "Block" },
            cx.listener(move |app, _, _, cx| app.block_direct_contact(&block_target, !blocked, cx))).icon("ban"));
        let header = ui::workspace_header()
            .child(IconButton::new("dm-back", "arrow-left").tooltip("Back to server")
                .on_click(cx.listener(|app, _, _, cx| app.show_room(RoomView::Chat, cx))))
            .child(ui::avatar(&contact.name, 32., false, false))
            .child(div().flex_1().min_w_0()
                .child(div().truncate().text_size(text_heading()).font_weight(FontWeight::SEMIBOLD).child(contact.name.clone()))
                .child(div().flex().items_center().gap(space::XS).text_size(text_caption()).text_color(muted_foreground())
                    .child(ui::status_dot(contact.online)).child(if contact.online { "Online" } else { "Offline" })
                    .child("· End-to-end encrypted")))
            .when_some(primary_route.clone(), |header, address| {
                let verified = self.direct_safety(&address).is_some_and(|(_, verified)| verified);
                let available = self.direct_safety(&address).is_some();
                let poke = (!blocked).then(|| self.poke_target(&address.origin, &address.peer, &contact.name)).flatten();
                header
                    .when_some(poke, |header, target| {
                        let wait = self.poke_cooldown(&address.origin);
                        header.child(IconButton::new("dm-poke", "bell-ring").tooltip(if wait > 0 { format!("Poke again in {wait}s") } else { format!("Poke {}", contact.name) })
                            .disabled(wait > 0).on_click(cx.listener(move |app, _, _, cx| app.show_poke_dialog(target.clone(), cx))))
                    })
                    .child(Button::new("dm-safety").icon("shield-check").label(if verified { "Verified" } else { "Safety code" })
                        .disabled(!available).on_click(cx.listener(move |app, _, _, cx| app.show_direct_safety(address.clone(), cx))))
            })
            .when(count > 1, |header| header.child(self.direct_route_menu(&active, destinations.first(), cx)))
            .child(ContextMenu::new("dm-actions").open_on_click(true).menu(actions)
                .child(ui::icon_button("dm-actions-open", "ellipsis")));

        let local_history = self.sync_direct_rows(&active);
        let Some(room) = &self.direct.composer else { return div().flex().flex_col().size_full().child(header) };
        let app = cx.weak_entity();
        let timeline = list(room.list.clone(), move |index, window, cx| {
            app.update(cx, |app, cx| app.live_direct_row(index, window, cx)).unwrap_or_else(|_| div().into_any_element())
        }).flex_1().min_h_0().min_w_0().py(space::SM);
        let (older, busy, history_error) = self.direct_history_status(&active);
        let status = if blocked {
            Some(format!("You blocked {}. Unblock them to exchange messages.", contact.name))
        } else if let Some(error) = self.direct_peer_status(&active) {
            Some(error)
        } else if destinations.is_empty() {
            Some("No connected server can deliver a message to this contact right now.".into())
        } else if !contact.online {
            Some("This contact is offline. The server delivers your messages when they next connect.".into())
        } else {
            None
        };
        let history_target = active.clone();
        let body = div().id("direct-chat").flex().flex_col().size_full()
            .when(self.direct_file_limit().is_some(), |body| body.on_drop(cx.listener(|app, paths: &ExternalPaths, _, cx| {
                app.add_direct_paths(paths.paths().to_vec(), cx);
            })))
            .child(header)
            .when(older || busy || local_history || history_error.is_some(), |body| {
                body.child(div().flex().flex_col().items_center().p(space::SM).gap(space::XS)
                    .when_some(history_error.clone(), |row, error| row.child(ui::form_error(error)))
                    .child(Button::new("direct-older").small().ghost().disabled(busy)
                        .label(if busy { "Loading messages…" } else if history_error.is_some() { "Retry history" } else { "Load older messages" })
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(room) = &mut app.direct.composer { room.limit += 50; }
                            if !local_history { app.older_direct(&history_target, cx); }
                            cx.notify();
                        }))))
            })
            .when(room.rows.is_empty(), |body| body.child(div().flex_1().flex().items_center().justify_center()
                .child(ui::hint_text(if busy { "" } else { "No messages yet." }))))
            .when(!room.rows.is_empty(), |body| body.child(timeline))
            .when_some(status, |body, status| body.child(div().px(ui_gap()).child(
                ui::notice(Some(if blocked { "ban" } else { "info" }), status))))
            .when(self.direct_typing(&active), |body| body.child(div().px(ui_gap()).child(ui::hint_text(format!("{} is typing…", contact.name)))))
            .when_some(self.direct.error.clone(), |body, error| body.child(div().px(ui_gap()).child(ui::form_error(error))))
            .child(self.live_direct_composer(&active, &contact.name, cx));
        div().size_full().child(body)
    }

    fn direct_route_menu(&self, active: &Address, destination: Option<&Address>, cx: &mut Context<Self>) -> impl IntoElement {
        let mut menu = Menu::new();
        for (route, online, available) in self.direct_routes(active) {
            let name = self.direct_server_name(&route.origin);
            let status = if Some(&route) == destination { "Delivery route" }
                else if available && online { "Online" }
                else if available { "Queues messages" }
                else { "Unavailable" };
            let available = self.direct_safety(&route).is_some();
            menu = menu.item(MenuItem::new(format!("{name} · {status}"),
                cx.listener(move |app, _, _, cx| app.show_direct_safety(route.clone(), cx)))
                .icon("shield-check").disabled(!available));
        }
        ContextMenu::new("dm-routes").open_on_click(true).menu(menu)
            .child(IconButton::new("dm-route-button", "cable").tooltip("Contact routes"))
    }

    fn live_direct_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(room) = &self.direct.composer else { return div().into_any_element() };
        let Some((address, reference)) = room.rows.get(index) else { return div().into_any_element() };
        let Some(entry) = self.direct_entry(address, reference).cloned() else { return div().into_any_element() };
        let own = reference.sender_id == address.owner;
        let name = if own { self.account_name().to_string() }
            else { self.contact(address).map_or_else(|| "Contact".into(), |contact| contact.name) };
        let can_edit = self.direct_editable(address, &entry);
        let compact = self.prefs.density == Density::Compact;
        let grouped = self.checks.contains("chat.group") && index.checked_sub(1).and_then(|previous| room.rows.get(previous))
            .filter(|(route, previous)| route == address && previous.sender_id == reference.sender_id)
            .and_then(|(address, reference)| self.direct_entry(address, reference))
            .is_some_and(|previous| entry.created_at.saturating_sub(previous.created_at) < 5 * 60 * 1000);
        let show_avatar = self.checks.contains("chat.avatars");
        let time = chat_time(entry.created_at, self.prefs.clock.twenty_four());
        let size = if compact { 24. } else { 32. };

        let selection = window.use_keyed_state(SharedString::from(format!("dm-{}-{}-{}", address.origin, reference.id, entry.edited_at.unwrap_or_default())), cx, |_, _| Default::default());
        let text = crate::rich_text::view::message(&entry.content.text, entry.content.html.as_deref(), self.prefs.clock.twenty_four()).selectable(selection);
        let copy = text.selected_text(cx).unwrap_or_else(|| entry.content.text.clone());
        let mut menu = Menu::new().when(!copy.is_empty(), |menu| {
            menu.item(MenuItem::new("Copy message", cx.listener(move |_, _, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
            })).icon("copy"))
        });
        if can_edit {
            let (edit_address, edit) = (address.clone(), entry.clone());
            let (delete_address, delete) = (address.clone(), entry.clone());
            menu = menu.when(entry.content.sticker_id.is_none(), |menu| menu.item(MenuItem::new("Edit", cx.listener(move |app, _, window, cx| {
                app.direct_edit(edit_address.clone(), edit.clone(), cx);
                if let Some(room) = &app.direct.composer { window.focus(&room.editor.read(cx).focus_handle(cx), cx); }
            })).icon("pencil")))
                .item(MenuItem::new("Delete", cx.listener(move |app, _, _, cx| app.confirm_direct_delete(delete_address.clone(), delete.clone(), cx)))
                    .icon("trash-2").destructive());
        }

        let attachments: Vec<_> = entry.content.attachments.iter().enumerate().map(|(index, descriptor)| {
            let file = self.direct_attachment(address, &entry, index);
            div().id(("direct-file", index)).flex().items_center().gap(space::SM).p(space::SM).rounded(radius_md()).border_1().border_color(border())
                .child(ui::icon("paperclip", 14., muted_foreground()))
                .child(div().flex_1().truncate().child(descriptor.name.clone()))
                .when_some(file, |row, file| {
                    let save = file.clone();
                    let kind = file.kind();
                    row.when(kind == MediaKind::Image || (kind != MediaKind::File && cfg!(feature = "video")), |row| {
                        row.child(IconButton::new("view-direct-file", if kind == MediaKind::Image { "image" } else { "play" }).tooltip("Open attachment")
                            .on_click(cx.listener(move |app, _, _, cx| app.open_chat_viewer(file.clone(), cx))))
                    }).child(IconButton::new("save-direct-file", "download").tooltip("Download attachment")
                        .on_click(cx.listener(move |app, _, _, cx| app.save_chat_attachment(save.clone(), cx))))
                })
        }).collect();
        ContextMenu::new(SharedString::from(format!("dm-message-{}-{}", address.origin, reference.id))).menu(menu)
            .flex().gap(space::MD).w_full().px(ui_gap()).py(if grouped { space::XXS } else { space::SM })
            .when(show_avatar, |row| row.child(div().w(px(size)).flex_none().when(!grouped, |row| row.child(ui::avatar(&name, size, false, false)))))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(space::XS).text_size(text_small())
                .when(!grouped, |row| row.child(div().flex().items_baseline().gap(space::SM)
                    .child(div().font_weight(FontWeight::BOLD).child(name))
                    .when(self.checks.contains("chat.timestamps"), |row| row.child(ui::hint_text(time)))
                    .when(self.contact_addresses(address).len() > 1, |row| row.child(ui::hint_text(self.direct_server_name(&address.origin))))))
                .when(!entry.content.text.is_empty(), |row| row.child(text))
                .when(entry.content.sticker_id.is_some() && entry.content.text.is_empty(), |row| row.child(ui::hint_text("Sticker")))
                .when(entry.edited_at.is_some(), |row| row.child(ui::hint_text("Edited")))
                .children(attachments))
            .into_any_element()
    }

    fn live_direct_composer(&self, active: &Address, name: &str, cx: &mut Context<Self>) -> Div {
        let Some(room) = &self.direct.composer else { return div() };
        let enabled = self.direct_composer_enabled(active);
        let editing = room.editing.is_some();
        let can_attach = self.direct_file_limit().is_some();
        let editor = room.editor.clone();
        editor.update(cx, |editor, _| {
            editor.set_disabled(!enabled);
            editor.set_placeholder(format!("Message @{name}"));
        });
        let focused = editor.read(cx).focused();
        let empty = editor.read(cx).doc().text().trim().is_empty()
            && room.editing.as_ref().map_or(room.files.is_empty(), |(_, entry)| entry.content.attachments.is_empty());
        div().flex().flex_col().gap(space::XS).flex_none().p(ui_gap())
            .when(editing, |body| body.child(div().flex().items_center().justify_between().child(ui::hint_text("Editing message"))
                .child(IconButton::new("cancel-direct-edit", "x").tooltip("Cancel edit").disabled(room.sending)
                    .on_click(cx.listener(|app, _, _, cx| app.cancel_direct_edit(cx))))))
            .when(!editing, |body| body.children(room.files.iter().enumerate().map(|(index, file)| {
                div().flex().items_center().justify_between().gap(space::SM)
                    .child(div().truncate().child(file.name.clone()))
                    .child(IconButton::new(("remove-direct-file", index), "x").tooltip("Remove attachment").disabled(room.sending)
                        .on_click(cx.listener(move |app, _, _, cx| app.drop_direct_file(index, cx))))
            })))
            .child(div().flex().flex_col().rounded(radius_lg()).border_1().border_color(if focused { primary() } else { input() }).bg(theme::field())
                .child(div().px(space::MD).py(space::SM).child(editor.clone()))
                .child(div().flex().justify_between().items_center().gap(space::XS).border_t_1().border_color(border()).p(space::XS)
                    .child(formatting_toolbar(&editor, !enabled, cx))
                    .child(div().flex().gap(space::XS)
                        .when(!editing, |row| row.child(IconButton::new("attach-direct", "paperclip").tooltip("Attach encrypted files")
                            .disabled(!can_attach).on_click(cx.listener(|app, _, _, cx| app.choose_direct_files(cx)))))
                        .child(IconButton::new("send-direct", if editing { "check" } else { "send" }).primary()
                            .tooltip(if editing { "Save edit (Enter)" } else { "Send (Enter)" })
                            .disabled(!enabled || empty).on_click(cx.listener(|app, _, _, cx| app.send_direct(cx)))))))
    }
}
