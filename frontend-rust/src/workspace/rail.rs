//! `ServerRail.svelte` and `ContactsPane.svelte`: the left-most column.

use gpui::{div, prelude::*, px, Context, FontWeight, IntoElement};

use crate::app::{KoreroApp, Route, RoomView, SettingsPage, RAIL_WIDTH};
use crate::data::CONTACTS;
use crate::theme::{self, *};
use crate::ui::{self, Variant};

impl KoreroApp {
    pub fn render_rail(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.server_rows();
        let servers = rows.into_iter().enumerate().map(|(index, server)| {
            let focused = index == self.focused_server;
            let body = div()
                .id(("rail-server", index))
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(8.))
                .min_h(px(44.))
                .px(px(8.))
                .py(px(6.))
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
                        .when_some(server.subtitle, |this, sub| {
                            this.child(div().truncate().text_size(text_caption()).text_color(muted_foreground()).child(sub))
                        }),
                );

            if server.connected {
                // `.active-server`: the server button plus a disconnect button.
                div()
                    .flex()
                    .rounded(radius_md())
                    .border_1()
                    .border_color(if focused { foreground() } else { input() })
                    .bg(field())
                    .child(body)
                    .child(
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
                            .child(ui::icon("x", 16., foreground())),
                    )
            } else {
                div()
                    .flex()
                    .rounded(radius_md())
                    .border_1()
                    .border_color(border())
                    .bg(field())
                    .child(body)
            }
        });

        let top = div()
            .id("rail-top")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(12.))
            .py(px(16.))
            .child(div().mb(px(20.)).py(px(2.)).child(ui::logo(112.)))
            .child(
                ui::button("rail-connect", Variant::Outline, ui::Size::Default)
                    .w_full()
                    .justify_start()
                    .px(px(8.))
                    .child(ui::icon("plus", 18., foreground()))
                    .child("Connect to server")
                    .on_click(cx.listener(|this, _, _, cx| this.open_connect(None, cx))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .mt(px(20.))
                    .child(ui::section_label("Servers"))
                    .children(servers),
            )
            .child(self.render_contacts(cx));

        let settings_active = matches!(self.route, Route::Settings(_));
        let account = self.account_name();
        let online = self.account_online();
        let bottom = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(10.))
            .border_t_1()
            .border_color(border())
            .text_size(text_small())
            .child(
                div()
                    .id("account-profile")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(8.))
                    .p(px(2.))
                    .rounded(radius_md())
                    .cursor_pointer()
                    .hover(|s| s.bg(control_hover()))
                    .on_click(cx.listener(|this, _, _, cx| this.go(Route::Settings(SettingsPage::Account), cx)))
                    .child(ui::avatar(&account, 32., false, false))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(div().truncate().font_weight(FontWeight::BOLD).child(account.clone()))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .text_size(text_caption())
                                    .text_color(muted_foreground())
                                    .child(ui::status_dot(online))
                                    .child(if online { "Online" } else { "Offline" }),
                            ),
                    ),
            )
            .child(
                ui::icon_button_pressed("rail-settings", "settings-2", settings_active)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let route = if matches!(this.route, Route::Settings(_)) {
                            Route::Workspace
                        } else {
                            Route::Settings(SettingsPage::Account)
                        };
                        this.go(route, cx)
                    })),
            );

        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(RAIL_WIDTH))
            .h_full()
            .bg(muted())
            .child(top)
            .child(bottom)
    }

    fn render_contacts(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.contacts_open;
        let summary = div()
            .id("contacts-summary")
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(40.))
            .px(px(10.))
            .py(px(8.))
            .rounded(radius_md())
            .text_size(text_small())
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .hover(|s| s.bg(control_hover()))
            .on_click(cx.listener(|this, _, _, cx| {
                this.contacts_open = !this.contacts_open;
                cx.notify();
            }))
            .child(ui::icon("user-round", 16., muted_foreground()))
            .child(div().flex_1().truncate().child("Contacts"))
            .child(ui::icon(if open { "chevron-down" } else { "chevron-right" }, 14., muted_foreground()));

        let selected = match self.room_view {
            RoomView::Contact(index) if self.route == Route::Workspace => Some(index),
            _ => None,
        };
        // Direct messages aren't implemented natively yet, so live mode lists no sample contacts.
        let contacts: &[_] = if self.live.is_some() { &[] } else { CONTACTS };
        let live = self.live.is_some();
        let rows = contacts.iter().enumerate().map(|(index, contact)| {
            let current = selected == Some(index);
            div()
                .id(("contact", index))
                .flex()
                .items_center()
                .gap(px(8.))
                .min_h(px(36.))
                .p(px(6.))
                .rounded(radius_sm())
                .text_size(text_small())
                .cursor_pointer()
                .when(current, |this| this.bg(theme::mix(primary(), 0.14, background())))
                .hover(|s| s.bg(control_hover()))
                .on_click(cx.listener(move |this, _, _, cx| this.show_room(RoomView::Contact(index), cx)))
                .child(
                    div()
                        .flex_none()
                        .mx(px(4.))
                        .size(px(8.))
                        .rounded_full()
                        .bg(if contact.online { success() } else { muted_foreground() }),
                )
                .child(div().flex_1().min_w_0().truncate().child(contact.name))
                .when(contact.blocked, |this| this.child(ui::icon("ban", 13., muted_foreground())))
                .when(contact.unread > 0, |this| {
                    this.child(
                        div()
                            .flex_none()
                            .min_w(px(18.))
                            .px(px(4.))
                            .rounded_full()
                            .bg(primary())
                            .text_color(primary_foreground())
                            .text_size(text_caption())
                            .text_center()
                            .child(contact.unread.to_string()),
                    )
                })
        });

        div()
            .mt(px(16.))
            .rounded(radius_md())
            .border_1()
            .border_color(border())
            .bg(field())
            .child(summary)
            .when(open, |this| {
                this.child(
                    div().p(px(6.)).border_t_1().border_color(border()).child(
                        div()
                            .id("contact-search")
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .min_h(px(32.))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(radius_sm())
                            .border_1()
                            .border_color(input())
                            .bg(muted())
                            .text_color(muted_foreground())
                            .text_size(text_small())
                            .cursor_text()
                            .hover(|s| s.bg(control_hover()))
                            .child(ui::icon("search", 14., muted_foreground()))
                            .child("Search DMs"),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .p(px(4.))
                        .border_t_1()
                        .border_color(border())
                        .children(rows)
                        .when(live, |this| {
                            this.child(
                                div()
                                    .p(px(6.))
                                    .text_size(text_small())
                                    .text_color(muted_foreground())
                                    .child("Direct messages aren’t available in the native client yet."),
                            )
                        }),
                )
            })
    }
}
