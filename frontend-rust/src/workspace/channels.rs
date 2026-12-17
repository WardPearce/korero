//! `ChannelPane.svelte`, `ChannelMember.svelte` and `VoiceToolbar.svelte`.

use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, IntoElement, MouseButton, SharedString};

use crate::app::{KoreroApp, Modal, RoomView, CHANNEL_WIDTH};
use crate::components::{ContextMenu, Menu, MenuItem};
use crate::data::Member;
use crate::theme::{self, *};
use crate::ui::{self, Size, Variant};

/// Width of the expander column (`--channel-label-inset`).
const LABEL_INSET: f32 = 26.;

impl KoreroApp {
    pub fn render_channel_pane(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.focused_snapshot();
        let connected = self.server_connected();
        let total_online = match snapshot {
            Some(snapshot) => snapshot.presence.len(),
            None => self.channels.iter().map(|c| c.members.len()).sum(),
        };
        let total = match (&self.live, snapshot) {
            (None, _) => Some(128),
            (Some(_), snapshot) => snapshot.and_then(|s| s.total_users).map(|n| n as usize),
        };

        let top = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .min_h(px(70.))
            .p(ui_gap())
            .border_b_1()
            .border_color(border())
            .overflow_hidden()
            .when_some(snapshot.and_then(|snapshot| snapshot.banner_image_url.clone()), |top, url| {
                top.child(super::artwork::artwork(url).absolute().inset_0().size_full())
                    .child(div().absolute().inset_0().bg(muted().opacity(0.72)))
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(text_heading())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if connected { self.server_name() } else { "No server connected".into() }),
            )
            .when(connected && self.can_administer_server(self.focused_server), |top| top.child(
                ui::button("server-settings", Variant::Outline, Size::Icon)
                    .relative()
                    .border_color(border())
                    .bg(theme::card())
                    .child(ui::icon("settings-2", 18., muted_foreground()))
                    .on_click(cx.listener(|this, _, _, cx| this.open_server_settings(cx))),
            ));

        let counts = div()
            .flex()
            .flex_wrap()
            .gap(px(16.))
            .px(ui_gap())
            .py(px(5.))
            .border_b_1()
            .border_color(border())
            .text_size(text_small())
            .text_color(muted_foreground())
            .when_some(total, |this, total| this.child(format!("{total} total")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().size(px(6.)).rounded_full().bg(success()))
                    .child(format!("{total_online} online")),
            );

        let has_channels = !self.channels.is_empty();
        let search = div().m(px(12.)).flex().items_center().gap(px(8.)).child(if self.channel_search_open {
            div()
                .flex()
                .flex_1()
                .items_center()
                .gap(px(8.))
                .child(ui::input("", "Find a channel").child(ui::icon("search", 16., muted_foreground())).flex_row_reverse())
                .child(ui::icon_button("close-search", "x").on_click(cx.listener(|this, _, _, cx| {
                    this.channel_search_open = false;
                    cx.notify();
                })))
                .into_any_element()
        } else {
            ui::button("search-channels", Variant::Outline, Size::Default)
                .flex_1()
                .justify_start()
                .child(ui::icon("search", 16., muted_foreground()))
                .child("Search channels")
                .map(|button| {
                    if has_channels {
                        button.on_click(cx.listener(|this, _, _, cx| {
                            this.channel_search_open = true;
                            cx.notify();
                        }))
                    } else {
                        button.opacity(0.6).text_color(muted_foreground())
                    }
                })
                .into_any_element()
        });

        let roots: Vec<usize> = self.channels.iter().filter(|c| c.parent.is_none()).map(|c| c.id).collect();
        let list = div()
            .id("channel-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(12.))
            .pb(px(12.))
            .children(roots.into_iter().map(|id| self.channel_item(id, cx)))
            .when(self.channels.is_empty(), |this| this.child(self.channel_pane_status()));

        let footer = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .py(px(8.))
            .border_t_1()
            .border_color(border())
            .when(connected && self.can_create_channel(), |footer| footer.child(
                ui::button_with("new-channel", Variant::Outline, Some("plus"), "Channel")
                    .on_click(cx.listener(|this, _, _, cx| this.open_create_channel(cx))),
            ))
            .when(connected, |footer| footer.child(ui::button_with("activities", Variant::Outline, Some("gamepad-2"), "Activities")));
        #[cfg(feature = "screen-share")]
        let footer = footer.when(connected, |footer| footer.child(self.screen_share_button(cx)));

        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(CHANNEL_WIDTH))
            .h_full()
            .bg(muted())
            .child(top)
            .when(self.live.is_none() || snapshot.is_some(), |this| this.child(counts))
            .child(self.voice_toolbar(cx))
            .when_some(self.live.as_ref().and_then(|live| live.notice.clone()).or_else(|| self.voice_error()), |this, notice| {
                this.child(div().px(px(12.)).pt(px(8.)).child(ui::form_error(notice)))
            })
            .child(search)
            .child(list)
            .when(connected, |this| this.child(footer))
    }

    fn channel_item(&self, id: usize, cx: &mut Context<Self>) -> AnyElement {
        let channel = self.channel(id);
        let children: Vec<usize> = self.channels.iter().filter(|c| c.parent == Some(id)).map(|c| c.id).collect();
        let expandable = !children.is_empty() || !channel.members.is_empty();
        let collapsed = self.collapsed.contains(&id);
        let selected = self.selected_channel == id && matches!(self.room_view, RoomView::Chat);

        let mut row = div()
            .id(("channel-row", id))
            .relative()
            .flex()
            .items_center()
            .min_h(px(44.))
            .rounded(radius_md())
            .border_1()
            .border_color(if selected { primary() } else { channel_border() })
            .bg(if selected { control_selected() } else { theme::card() })
            .shadow(shadow_raised())
            .font_weight(if selected { FontWeight::BOLD } else { FontWeight::SEMIBOLD })
            .cursor_pointer()
            .hover(|s| s.bg(control_hover()).border_color(theme::mix(border(), 0.45, primary())))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                this.selected_channel = id;
                this.show_room(RoomView::Chat, cx);
                // Double-click joins voice, like the Svelte tree.
                if event.click_count() >= 2 && this.voice_channel != Some(id) {
                    this.join_voice(id, None, cx);
                }
                cx.notify();
            }));

        if selected {
            row = row.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(ACCENT_BAR)
                    .rounded_l(radius_md())
                    .bg(primary()),
            );
        }

        let expander = div()
            .id(("channel-expander", id))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(LABEL_INSET))
            .h(px(40.))
            .rounded(radius_sm())
            .when(expandable, |this| {
                this.child(ui::icon(if collapsed { "chevron-right" } else { "chevron-down" }, 13., foreground()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if !this.collapsed.remove(&id) {
                            this.collapsed.insert(id);
                        }
                        cx.notify();
                    }))
            });

        let hidden_members: Vec<&Member> = if collapsed { self.members_beneath(id) } else { Vec::new() };

        let target = div()
            .flex()
            .flex_1()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .py(px(6.))
            .pr(px(12.))
            .when_some(channel.icon.clone(), |this, icon| this.child(ui::emoji(&icon, 16.)))
            .child(div().flex_1().min_w_0().truncate().child(channel.name.clone()))
            .when(channel.password, |this| this.child(ui::icon("lock-keyhole", 14., muted_foreground())))
            .when(!hidden_members.is_empty(), |this| {
                this.child(
                    div()
                        .flex()
                        .w_full()
                        .items_center()
                        .gap(px(4.))
                        .children(hidden_members.iter().take(6).map(|m| ui::avatar(&m.name, 22., m.speaking, m.afk.is_some()))),
                )
            });

        row = row.child(expander).child(target);

        let mut menu = Menu::new();
        if self.can_edit_channel(id) {
            menu = menu.item(MenuItem::new("Edit channel", cx.listener(move |this, _, _, cx| this.open_channel_settings(id, cx))).icon("pencil"));
        }
        if self.can_delete_channel(id) {
            menu = menu.item(MenuItem::new("Delete channel", cx.listener(move |this, _, _, cx| this.open_delete_channel(id, cx))).icon("trash-2").destructive());
        }
        let menu_id = channel.remote_id.as_ref().map_or_else(|| format!("channel-actions-{id}"), |id| format!("channel-actions-{id}"));
        let mut item = div().flex().flex_col().pt(px(10.)).child(ContextMenu::new(menu_id).child(row).menu(menu));

        if !collapsed && !channel.members.is_empty() {
            item = item.child(
                div()
                    .flex()
                    .flex_col()
                    .ml(px(LABEL_INSET))
                    .pt(px(4.))
                    .children(channel.members.iter().enumerate().map(|(i, m)| self.member_row(id, i, m, cx))),
            );
        }

        if !collapsed && !children.is_empty() {
            item = item.child(
                div()
                    .flex()
                    .flex_col()
                    .ml(px(LABEL_INSET / 2.))
                    .pl(px(8.))
                    .border_l_1()
                    .border_color(guide())
                    .children(children.into_iter().map(|child| self.channel_item(child, cx))),
            );
        }

        item.into_any_element()
    }

    fn members_beneath(&self, id: usize) -> Vec<&Member> {
        let mut found: Vec<&Member> = self.channel(id).members.iter().collect();
        for child in self.channels.iter().filter(|c| c.parent == Some(id)) {
            found.extend(self.members_beneath(child.id));
        }
        found
    }

    fn member_row(&self, channel: usize, index: usize, member: &Member, cx: &mut Context<Self>) -> impl IntoElement {
        let own_account = self.focused_snapshot().map(|s| s.account.id.clone());
        let mut states: Vec<AnyElement> = Vec::new();
        if member.talk_request {
            states.push(ui::icon("hand", 16., accent()).into_any_element());
        }
        if member.deafened {
            states.push(ui::icon("headphone-off", 16., muted_foreground()).into_any_element());
        }
        if member.muted {
            states.push(ui::icon("mic-off", 16., muted_foreground()).into_any_element());
        }

        let name_line = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .child(div().truncate().child(member.name.clone()))
            .when(member.sharing_screen, |this| this.child(ui::icon("monitor-up", 16., destructive())))
            .when_some(member.role.clone(), |this, role| this.child(ui::badge(role, true).text_size(text_small())))
            .when_some(member.badge.clone(), |this, badge| this.child(ui::badge(badge, false).text_size(text_small())));

        let details = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(name_line)
            .when_some(member.afk.clone(), |this, message| {
                this.child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(6.))
                        .min_w_0()
                        .child(div().text_size(text_caption()).font_weight(FontWeight::BOLD).child("AFK"))
                        .child(div().truncate().text_size(text_caption()).text_color(muted_foreground()).child(message)),
                )
            });

        div()
            .id(("member", channel * 100 + index))
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .px(px(6.))
            .py(px(5.))
            .rounded(radius_sm())
            .font_weight(FontWeight::NORMAL)
            .cursor_pointer()
            .hover(|s| s.bg(control_hover()))
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                if event.click_count() >= 2 {
                    this.show_room(RoomView::Contact(0), cx);
                }
            }))
            // Right-click sets their volume (`MemberMenu`), except for yourself.
            .when_some(member.account_id.clone().filter(|account| Some(account.as_str()) != own_account.as_deref()), |this, account| {
                let name = member.name.to_string();
                this.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_member_volume(account.clone(), name.clone(), cx);
                    }),
                )
            })
            .child(ui::avatar(&member.name, 32., member.speaking, member.afk.is_some()))
            .child(details)
            .when(!states.is_empty(), |this| this.child(div().flex().flex_none().gap(px(4.)).children(states)))
    }

    /// What the channel list shows when there are no channels to draw: no servers yet, or the
    /// focused server's connection state.
    fn channel_pane_status(&self) -> Div {
        use korero_client::Phase;
        let live = self.live.as_ref();
        let server = live.and_then(|live| live.servers.get(self.focused_server));
        let message: SharedString = match (server, self.focused_phase()) {
            (Some(_), Some(Phase::Online)) => "This server has no channels you can see.".into(),
            (Some(server), _) if !server.idle() => server.status().unwrap_or_else(|| "Connecting…".into()),
            _ => "Connect to view channels.".into(),
        };
        div().pt(px(4.)).child(ui::hint_text(message))
    }

    /// `VoiceToolbar.svelte`: mic, deafen, AFK and leave controls.
    /// Shown whenever a server is focused; the controls are disabled until it's connected.
    pub fn voice_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let enabled = self.live.is_none() || self.focused_snapshot().is_some();
        // A disabled control: dimmed and inert, like `<Button disabled>`.
        let gate = |button: gpui::Stateful<Div>, listener: Box<dyn Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App)>| {
            if enabled { button.on_click(listener) } else { button.opacity(0.5).cursor_default() }
        };
        let split = |main: gpui::Stateful<Div>, chevron_id: &'static str| {
            div()
                .flex()
                .flex_none()
                .w(px(57.))
                .child(main.rounded_r(px(0.)))
                .child(
                    ui::button(chevron_id, Variant::Outline, Size::Icon)
                        .w(px(22.))
                        .ml(px(-1.))
                        .rounded_l(px(0.))
                        .when(!enabled, |button| button.opacity(0.5).cursor_default())
                        .child(ui::icon("chevron-down", 14., foreground())),
                )
        };

        let active_off = |button: gpui::Stateful<Div>, on: bool| {
            if on {
                button
                    .border_color(theme::mix(destructive(), 0.55, border()))
                    .bg(theme::mix(destructive(), 0.18, background()))
            } else {
                button
            }
        };

        let mic = active_off(
            gate(
                ui::button("voice-mic", Variant::Outline, Size::Icon)
                    .child(ui::icon(if self.muted { "mic-off" } else { "mic" }, 18., if self.muted { destructive() } else { foreground() })),
                Box::new(cx.listener(|this, _, _, cx| this.toggle_mute(cx))),
            ),
            self.muted,
        );
        let deafen = active_off(
            gate(
                ui::button("voice-deafen", Variant::Outline, Size::Icon).child(ui::icon(
                    if self.deafened { "headphone-off" } else { "headphones" },
                    18.,
                    if self.deafened { destructive() } else { foreground() },
                )),
                Box::new(cx.listener(|this, _, _, cx| this.toggle_deafen(cx))),
            ),
            self.deafened,
        );

        let afk_main = gate(
            ui::button("voice-afk", Variant::Outline, Size::Default)
                .when(self.afk, |this| this.border_color(primary()).bg(control_selected()))
                .child(if self.afk { "AFK (away)" } else { "AFK" }),
            Box::new(cx.listener(|this, _, _, cx| this.toggle_afk(cx))),
        );
        let afk = div()
            .flex()
            .flex_none()
            .child(afk_main.rounded_r(px(0.)))
            .child(gate(
                ui::button("voice-afk-menu", Variant::Outline, Size::Icon)
                    .w(px(22.))
                    .ml(px(-1.))
                    .rounded_l(px(0.))
                    .child(ui::icon("chevron-down", 14., foreground())),
                Box::new(cx.listener(|this, _, _, cx| {
                    let current = this.focused_snapshot().and_then(|s| s.me()).and_then(|m| m.afk_message.clone()).unwrap_or_default();
                    this.set_field(crate::app::TextField::AfkMessage, current);
                    this.active_field = Some(crate::app::TextField::AfkMessage);
                    this.open_modal(Modal::AfkMessage, cx)
                })),
            ));

        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .py(px(8.))
            .border_b_1()
            .border_color(border())
            .child(split(mic, "voice-mic-menu"))
            .child(split(deafen, "voice-deafen-menu"))
            .when(self.voice_channel.is_some(), |toolbar| {
                toolbar.child(ui::icon_button("voice-leave", "phone-off").on_click(cx.listener(|this, _, _, cx| this.leave_voice(cx))))
            })
            .child(afk)
    }
}
