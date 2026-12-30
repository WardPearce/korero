//! `ServerRail.svelte` and `ContactsPane.svelte`: the left-most column.

use crate::i18n::t;
use std::{cell::Cell, rc::Rc};

use gpui::{canvas, div, prelude::*, px, App, Bounds, Context, CursorStyle, FontWeight, IntoElement, Pixels, SharedString, Window};

use crate::app::{KoreroApp, Modal, Route, RoomView, TextField};
use crate::components::{icon, logo, Button, ContextMenu, CountBadge, Menu, MenuItem, SectionLabel, StatusDot};
use crate::data::CONTACTS;
use crate::theme::{self, *};

use super::channels::DragLabel;

impl KoreroApp {
    /// `ServerContextMenu`: connection info, server settings, auto-connect and removal.
    fn server_menu(&self, index: usize, connected: bool, cx: &mut Context<Self>) -> Menu {
        let live = self.live.as_ref();
        let auto_connect = live.and_then(|live| live.servers.get(index)).map(|server| server.saved.auto_connect);
        let admin = self.can_administer_server(index);
        Menu::new()
            .when(live.is_some(), |menu| {
                menu.item(MenuItem::new(t("app.connectionInfo"), cx.listener(move |this, _, _, cx| this.open_modal(Modal::ConnectionInfo(index), cx))).icon("cable"))
            })
            .when(admin && connected, |menu| {
                menu.item(
                    MenuItem::new(
                        t("app.serverSettings"),
                        cx.listener(move |this, _, _, cx| {
                            if this.live.is_some() && this.focused_server != index {
                                this.focus_server(index, cx);
                            }
                            this.focused_server = index;
                            this.open_server_settings(cx);
                        }),
                    )
                    .icon("settings"),
                )
            })
            .when_some(auto_connect, |menu, enabled| {
                menu.item(
                    MenuItem::new(
                        if enabled { t("app.disableAutoConnect") } else { t("app.enableAutoConnect") },
                        cx.listener(move |this, _, _, cx| this.set_auto_connect(index, !enabled, cx)),
                    )
                    .icon("power"),
                )
            })
            .when(connected, |menu| {
                menu.item(MenuItem::new(t("native.rail.disconnect"), cx.listener(move |this, _, _, cx| this.disconnect_server(index, cx))).icon("arrow-down-left"))
            })
            .when(live.is_some_and(|live| live.servers.len() > 1), |menu| {
                let order = self.rail_order();
                let position = order.iter().position(|&i| i == index);
                let (first, last) = (position == Some(0), position == Some(order.len() - 1));
                menu.separator()
                    .item(MenuItem::new(t("native.rail.moveUp"), cx.listener(move |this, _, _, cx| this.nudge_server(index, false, cx))).icon("arrow-up").disabled(first))
                    .item(MenuItem::new(t("native.rail.moveDown"), cx.listener(move |this, _, _, cx| this.nudge_server(index, true, cx))).icon("arrow-down").disabled(last))
            })
            .separator()
            .when(live.is_some(), |menu| {
                menu.item(MenuItem::new(t("app.removeServer"), cx.listener(move |this, _, _, cx| this.open_modal(Modal::RemoveServer(index), cx))).icon("trash-2").destructive())
            })
    }

    pub fn render_rail(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows: Vec<_> = self.server_rows().into_iter().map(Some).collect();
        let reorderable = self.live.is_some() && rows.len() > 1;
        let servers: Vec<_> = self
            .rail_order()
            .into_iter()
            .filter_map(|index| Some((index, rows.get_mut(index)?.take()?)))
            .map(|(index, server)| {
                let focused = index == self.focused_server;
                let body = div()
                    .id(("rail-server", index))
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(space::MD)
                    .min_h(sizes::ROW_HEIGHT)
                    .px(space::MD)
                    .py(space::SM)
                    .rounded(radius_md())
                    .text_size(text_small())
                    .cursor_pointer()
                    .hover(|s| s.bg(control_hover()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.live.is_some() {
                            this.focus_server(index, cx);
                        } else {
                            this.focused_server = index;
                            this.show_room(RoomView::Chat, cx);
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(div().truncate().font_weight(FontWeight::BOLD).child(server.name.clone()))
                            .when_some(server.subtitle, |this, sub| this.child(div().truncate().text_size(text_caption()).text_color(muted_foreground()).child(sub))),
                    );

                let row = ContextMenu::new(("rail-server-menu", index))
                    .menu(self.server_menu(index, server.connected, cx))
                    .flex()
                    .rounded(radius_md())
                    .border_1()
                    .bg(field())
                    .child(body);
                let row = if reorderable { self.server_drag_row(row, index, server.name.clone(), cx) } else { row };
                if server.connected {
                    // `.active-server`: the server button plus a disconnect button.
                    row.border_color(if focused { foreground() } else { input() }).child(
                        div()
                            .id(("rail-disconnect", index))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .w(px(40.))
                            .border_l_1()
                            .border_color(border())
                            .rounded_r(radius_md())
                            .cursor_pointer()
                            .hover(|s| s.bg(control_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| this.disconnect_server(index, cx)))
                            .child(icon("x", 16., foreground())),
                    )
                } else {
                    row.border_color(border())
                }
            })
            .collect();

        let top = div()
            .id("rail-top")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(space::LG)
            .py(space::XL)
            .child(div().mb(space::XXL).py(space::XXS).child(logo(112.)))
            .child(
                Button::new("rail-connect")
                    .icon("plus")
                    .label(t("rail.connect"))
                    .w_full()
                    .justify_start()
                    .px(space::MD)
                    .on_click(cx.listener(|this, _, _, cx| this.open_connect(None, cx))),
            )
            .child(div().flex().flex_col().gap(space::XS).mt(space::XXL).child(SectionLabel::new(t("rail.servers"))).children(servers))
            .when(self.live.is_none(), |top| top.child(self.render_contacts(cx)))
            .when(self.live.is_some(), |top| top.child(self.render_live_contacts(cx)));

        div().flex().flex_col().flex_none().w(px(self.rail_width())).h_full().bg(muted()).child(top).child(self.account_button(cx))
    }

    /// The account footer: one button with your avatar, name and connection state that opens
    /// settings at the page you last used this run (General at first), or closes them.
    fn account_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let account = self.account_name();
        let own_account = self.focused_snapshot().map(|snapshot| snapshot.account.id.clone());
        let online = self.account_online();
        let in_settings = matches!(self.route, Route::Settings(_));
        div().flex_none().p(space::MD).border_t_1().border_color(border()).child(
            div()
                .id("account-button")
                .flex()
                .items_center()
                .gap(space::MD)
                .w_full()
                .p(space::SM)
                .rounded(radius_lg())
                .border_1()
                .border_color(if in_settings { primary() } else { gpui::transparent_black() })
                .when(in_settings, |this| this.bg(control_selected()))
                .text_size(text_small())
                .cursor_pointer()
                .hover(|s| s.bg(control_hover()).border_color(border()))
                .on_click(cx.listener(|this, _, _, cx| {
                    let route = if matches!(this.route, Route::Settings(_)) { Route::Workspace } else { Route::Settings(this.last_settings) };
                    this.go(route, cx)
                }))
                .child(self.account_avatar(&account, own_account.as_deref(), 32., cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().font_weight(FontWeight::BOLD).child(account))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .text_size(text_caption())
                                .text_color(muted_foreground())
                                .child(StatusDot::new(online))
                                .child(if online { t("native.rail.online") } else { t("app.status.offline") }),
                        ),
                )
                .child(icon("sliders-horizontal", 18., muted_foreground())),
        )
    }

    /// `ContactActions`: direct message, close and block.
    pub(super) fn contact_menu(&self, index: usize, blocked: bool, cx: &mut Context<Self>) -> Menu {
        Menu::new()
            .item(MenuItem::new(t("native.rail.directMessage"), cx.listener(move |this, _, _, cx| this.show_room(RoomView::Contact(index), cx))).icon("message-circle"))
            .item(
                MenuItem::new(
                    t("native.rail.close"),
                    cx.listener(move |this, _, _, cx| {
                        this.closed_contacts.insert(index);
                        if this.room_view == RoomView::Contact(index) {
                            this.show_room(RoomView::Chat, cx);
                        }
                        cx.notify();
                    }),
                )
                .icon("x"),
            )
            .separator()
            .item({
                let item = MenuItem::new(
                    if blocked { t("native.rail.unblock") } else { t("native.rail.block") },
                    cx.listener(move |this, _, _, cx| {
                        if !this.toggled_blocks.remove(&index) {
                            this.toggled_blocks.insert(index);
                        }
                        cx.notify();
                    }),
                )
                .icon("ban");
                if blocked { item } else { item.destructive() }
            })
    }

    fn contact_summary(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.contacts_open;
        div()
            .id("contacts-summary")
            .flex()
            .items_center()
            .gap(space::MD)
            .min_h(px(40.))
            .px(space::CONTROL_X)
            .py(space::MD)
            .rounded(radius_md())
            .text_size(text_small())
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .hover(|s| s.bg(control_hover()))
            .on_click(cx.listener(|this, _, _, cx| {
                this.contacts_open = !this.contacts_open;
                cx.notify();
            }))
            .child(icon("user-round", 16., muted_foreground()))
            .child(div().flex_1().truncate().child(t("native.rail.contacts")))
            .child(icon(if open { "chevron-down" } else { "chevron-right" }, 14., muted_foreground()))
    }

    fn render_contacts(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.contacts_open;
        let summary = self.contact_summary(cx);
        let selected = match self.room_view {
            RoomView::Contact(index) if self.route == Route::Workspace => Some(index),
            _ => None,
        };
        let rows: Vec<_> = CONTACTS
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.closed_contacts.contains(index))
            .map(|(index, contact)| {
                let current = selected == Some(index);
                let blocked = contact.blocked != self.toggled_blocks.contains(&index);
                ContextMenu::new(("contact", index))
                    .menu(self.contact_menu(index, blocked, cx))
                    .flex()
                    .items_center()
                    .gap(space::MD)
                    .min_h(px(36.))
                    .p(space::SM)
                    .rounded(radius_sm())
                    .text_size(text_small())
                    .cursor_pointer()
                    .when(current, |this| this.bg(theme::mix(primary(), 0.14, background())))
                    .hover(|s| s.bg(control_hover()))
                    .on_click(cx.listener(move |this, _, _, cx| this.show_room(RoomView::Contact(index), cx)))
                    .child(div().mx(space::XS).child(StatusDot::new(contact.online).size(8.)))
                    .child(div().flex_1().min_w_0().truncate().child(contact.name))
                    .when(blocked, |this| this.child(icon("ban", 13., muted_foreground())))
                    .when(contact.unread > 0, |this| this.child(CountBadge(contact.unread as usize)))
            })
            .collect();

        div()
            .mt(space::XL)
            .rounded(radius_md())
            .border_1()
            .border_color(border())
            .bg(field())
            .child(summary)
            .when(open, |this| {
                this.child(
                    div().p(space::SM).border_t_1().border_color(border()).child(
                        div()
                            .id("contact-search")
                            .flex()
                            .items_center()
                            .gap(space::MD)
                            .min_h(px(32.))
                            .px(space::MD)
                            .py(space::XS)
                            .rounded(radius_sm())
                            .border_1()
                            .border_color(input())
                            .bg(muted())
                            .text_color(muted_foreground())
                            .text_size(text_small())
                            .cursor_text()
                            .hover(|s| s.bg(control_hover()))
                            .child(icon("search", 14., muted_foreground()))
                            .child(t("native.rail.searchDms")),
                    ),
                )
                .child(
                    div().flex().flex_col().gap(space::XXS).p(space::XS).border_t_1().border_color(border()).children(rows),
                )
            })
    }

    fn render_live_contacts(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let contacts = self.contacts();
        let results = if self.direct.search_open { self.direct_search(&self.field_text(TextField::DirectSearch)) } else { Vec::new() };
        let rows: Vec<_> = contacts.into_iter().enumerate().map(|(index, contact)| {
            let address = contact.address;
            let (open, close, block) = (address.clone(), address.clone(), address.clone());
            let current = self.direct_selected(&address);
            let blocked = contact.blocked;
            let block_item = MenuItem::new(if blocked { t("native.rail.unblock") } else { t("native.rail.block") },
                cx.listener(move |app, _, _, cx| app.block_direct_contact(&block, !blocked, cx))).icon("ban");
            let menu = Menu::new()
                .item(MenuItem::new(t("native.rail.directMessage"), cx.listener(move |app, _, _, cx| app.open_direct_contact(open.clone(), cx))).icon("message-circle"))
                .item(MenuItem::new(t("native.rail.close"), cx.listener(move |app, _, _, cx| app.close_direct_contact(&close, cx))).icon("x"))
                .separator().item(if blocked { block_item } else { block_item.destructive() });
            ContextMenu::new(("live-contact", index)).menu(menu)
                .flex().items_center().gap(space::SM).min_h(px(36.)).p(space::SM).rounded(radius_sm())
                .text_size(text_small()).cursor_pointer().hover(|row| row.bg(control_hover()))
                .when(current, |row| row.bg(theme::mix(primary(), 0.14, background())))
                .on_click(cx.listener(move |app, _, _, cx| app.open_direct_contact(address.clone(), cx)))
                .child(StatusDot::new(contact.online).size(8.))
                .child(div().flex_1().truncate().child(contact.name))
                .when(blocked, |row| row.child(icon("ban", 13., muted_foreground())))
                    .when(contact.unread > 0, |row| row.child(CountBadge(contact.unread)))
        }).collect();
        div().mt(space::XL).rounded(radius_md()).border_1().border_color(border()).bg(field())
            .child(self.contact_summary(cx))
            .when(self.contacts_open, |body| body.child(
                div().p(space::SM).border_t_1().border_color(border()).flex().flex_col().gap(space::XS)
                    .child(self.form_input(TextField::DirectSearch, "live-contact-search", t("native.rail.searchDms"), cx)
                        .on_mouse_down(gpui::MouseButton::Left, cx.listener(|app, _, _, cx| {
                            app.direct.search_open = true;
                            cx.notify();
                        })))
                    .when(self.direct.search_open && !self.field_text(TextField::DirectSearch).trim().is_empty(), |body| {
                        body.when(results.is_empty(), |body| body.child(crate::ui::hint_text(t("native.rail.noMatchingMessages"))))
                            .children(results.into_iter().enumerate().map(|(index, (address, reference, name, text))| {
                                div().id(("direct-search-result", index)).p(space::XS).rounded(radius_md()).cursor_pointer()
                                    .hover(|row| row.bg(control_hover())).text_size(text_small())
                                    .on_click(cx.listener(move |app, _, _, cx| app.show_direct_result(address.clone(), &reference, cx)))
                                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(name))
                                    .child(div().truncate().text_color(muted_foreground()).child(text))
                            }))
                    })
                    .children(rows),
            ))
    }
}

/// A server row being dragged to a new place in the rail.
struct ServerDrag(usize);

impl KoreroApp {
    /// Lets the rail row be dragged onto another server, landing before or after it by which
    /// half the pointer is over (`ServerRail.svelte`'s hold and drag).
    fn server_drag_row(&self, row: ContextMenu, index: usize, name: SharedString, cx: &mut Context<Self>) -> ContextMenu {
        let area = Rc::new(Cell::new(Bounds::default()));
        let (measured, hover_area) = (area.clone(), area.clone());
        let color = primary();
        let after = |area: &Cell<Bounds<Pixels>>, window: &Window| {
            let bounds = area.get();
            window.mouse_position().y - bounds.top() >= bounds.size.height / 2.
        };
        row.relative()
            .cursor(CursorStyle::OpenHand)
            .on_drag(ServerDrag(index), move |_, _, _, cx: &mut App| cx.new(|_| DragLabel(name.clone())))
            .child(
                div()
                    .id(("rail-drop", index))
                    .absolute()
                    .inset_0()
                    .rounded(radius_md())
                    .child(canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {}).absolute().inset_0())
                    .drag_over(move |style, drag: &ServerDrag, window, _| {
                        if drag.0 == index {
                            style
                        } else if after(&hover_area, window) {
                            style.border_b_2().border_color(color)
                        } else {
                            style.border_t_2().border_color(color)
                        }
                    })
                    .on_drop(cx.listener(move |app, drag: &ServerDrag, window, cx| {
                        app.reorder_server(drag.0, index, after(&area, window), cx);
                    })),
            )
    }
}
