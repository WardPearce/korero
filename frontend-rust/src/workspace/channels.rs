//! `ChannelPane.svelte`, `ChannelMember.svelte` and `VoiceToolbar.svelte`.

mod drag;
pub(super) use drag::DragLabel;

use crate::i18n::{t, t_with};
use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, IntoElement, SharedString};
use korero_client::{Channel, Snapshot};
use serde_json::{json, Value};

use crate::app::{KoreroApp, Modal, RoomView, Route, SettingsPage, SliderKind, VoiceMenu};
use crate::components::{ContextMenu, Menu, MenuItem, Popover, Side, Tooltip};
use crate::data::{Member, CONTACTS};
use crate::theme::{self, *};
use crate::ui::{self, Size, Variant};

use super::{members::roles_menu, settings_support::SettingsScope};

/// Width of the expander column (`--channel-label-inset`).
const LABEL_INSET: f32 = 26.;

#[derive(Clone, Copy)]
enum Placement {
    Before,
    After,
    Inside,
}

impl Placement {
    fn name(self) -> &'static str {
        match self {
            Self::Before => "before",
            Self::After => "after",
            Self::Inside => "inside",
        }
    }

    fn parent(self, target: &Channel) -> Option<&str> {
        match self {
            Self::Inside => Some(&target.id),
            _ => target.parent_id.as_deref(),
        }
    }

    fn allowed(self, snapshot: &Snapshot, source: &Channel, target: &Channel) -> bool {
        if source.id == target.id || source.can_edit != Some(true) || target.can_edit != Some(true) {
            return false;
        }
        let parent = self.parent(target);
        if source.parent_id.as_deref() == parent {
            return true;
        }
        if source.can_reparent != Some(true) {
            return false;
        }
        if let Some(previous) = source.parent_id.as_deref() {
            if snapshot.channel(previous).is_none_or(|channel| channel.can_edit != Some(true)) {
                return false;
            }
        }
        let Some(parent) = parent else { return true };
        let Some(parent) = snapshot.channel(parent) else { return false };
        if parent.temporary || parent.can_edit != Some(true) {
            return false;
        }
        let mut ancestor = Some(parent);
        for _ in 0..snapshot.channels.len() {
            let Some(channel) = ancestor else { return true };
            if channel.id == source.id {
                return false;
            }
            ancestor = channel.parent_id.as_deref().and_then(|id| snapshot.channel(id));
        }
        ancestor.is_none()
    }
}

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

        let banner = snapshot.and_then(|snapshot| snapshot.banner_image_url.clone());
        let has_banner = banner.is_some();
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
            .when_some(banner, |top, url| {
                // Like the web client: a taller header with the title at the bottom, the image
                // blurred under a dark scrim, and a white title. The image overhangs the edges so
                // the blur doesn't fade out at them.
                top.items_end().min_h(px(112.)).text_color(gpui::white())
                    .child(super::artwork::blurred_artwork(url).absolute().top(px(-6.)).bottom(px(-6.)).left(px(-6.)).right(px(-6.)))
                    .child(div().absolute().inset_0().bg(gpui::black().opacity(0.72)))
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(text_heading())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if connected { self.server_name() } else { t("native.channels.noServerConnected").into() }),
            )
            .when(connected && self.can_administer_server(self.focused_server), |top| top.child(
                if has_banner {
                    // Pinned to the banner's top corner, as a translucent button. Built from
                    // the bare base: the Outline variant already sets a hover style.
                    ui::button_base("server-settings", Size::Icon).absolute().top(px(10.)).right(px(10.))
                        .border_color(gpui::white().opacity(0.35))
                        .bg(gpui::black().opacity(0.4))
                        .hover(|style| style.border_color(gpui::white().opacity(0.6)).bg(gpui::black().opacity(0.6)))
                        .child(ui::icon("settings-2", 18., gpui::white()))
                } else {
                    ui::button("server-settings", Variant::Outline, Size::Icon).relative()
                        .border_color(border())
                        .bg(theme::card())
                        .child(ui::icon("settings-2", 18., muted_foreground()))
                }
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
            .when_some(total, |this, total| this.child(t_with("channelPane.total", &[("value", &total)])))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().size(px(6.)).rounded_full().bg(success()))
                    .child(t_with("channelPane.online", &[("value", &total_online)])),
            );

        let has_channels = !self.channels.is_empty();
        let search = div().m(px(12.)).flex().items_center().gap(px(8.)).child(if self.channel_search_open {
            div()
                .flex()
                .flex_1()
                .items_center()
                .gap(px(8.))
                .child(ui::input("", t("channelPane.find")).child(ui::icon("search", 16., muted_foreground())).flex_row_reverse())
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
                .child(t("channelPane.search"))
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
                ui::button_with("new-channel", Variant::Outline, Some("plus"), t("channelPane.channel"))
                    .on_click(cx.listener(|this, _, _, cx| this.open_create_channel(cx))),
            ));
        #[cfg(feature = "screen-share")]
        let footer = footer.when(connected, |footer| footer.child(self.screen_share_button(cx)).child(self.camera_button(cx)));

        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(self.channel_width()))
            .h_full()
            .bg(muted())
            .child(top)
            .when(self.live.is_none() || snapshot.is_some(), |this| this.child(counts))
            .child(self.voice_toolbar(cx))
            .when_some(self.live.as_ref().and_then(|live| live.notice.clone()).or_else(|| self.voice_error()), |this, notice| {
                this.child(div().px(px(12.)).pt(px(8.)).child(ui::form_error(notice)))
            })
            .when_some(self.channel_order.feedback(), |this, feedback| this.child(div().px(px(12.)).pt(px(8.)).child(feedback)))
            .when_some(self.members.action.feedback().filter(|_| self.modal != Some(Modal::MemberAction)), |this, feedback| {
                this.child(div().px(px(12.)).pt(px(8.)).child(feedback))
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
        let background = self.remote_channel(id).and_then(|channel| channel.background_image_url.clone());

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
            .when_some(background, |row, url| {
                // Like the web client: the image under a dark scrim, with white text on top.
                row.overflow_hidden().text_color(gpui::white())
                    .child(super::artwork::artwork(url).absolute().inset_0().size_full().rounded(radius_md()))
                    .child(div().absolute().inset_0().rounded(radius_md()).bg(gpui::black().opacity(0.72)))
            })
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                this.selected_channel = id;
                this.show_room(RoomView::Chat, cx);
                // Double-click joins voice, or leaves it if already in this channel.
                if event.click_count() >= 2 {
                    if this.voice_channel == Some(id) {
                        this.leave_voice(cx);
                    } else {
                        this.join_voice(id, None, cx);
                    }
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
        let hidden_avatars: Vec<_> = hidden_members.iter().take(6)
            .map(|m| self.account_avatar(&m.name, m.account_id.as_deref(), 22., cx).speaking(m.speaking).afk(m.afk.is_some()))
            .collect();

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
                        .children(hidden_avatars),
                )
            });

        row = self.channel_drag_row(row.child(expander).child(target), id, cx);

        let menu_id = match (self.focused_live(), &channel.remote_id) {
            (Some(server), Some(id)) => format!("channel-actions-{}-{id}", server.saved.origin),
            _ => format!("channel-actions-{id}"),
        };
        let mut item = div().flex().flex_col().pt(px(10.)).child(ContextMenu::new(menu_id).child(row).menu(self.channel_menu(id, cx)));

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

    fn channel_menu(&self, id: usize, cx: &mut Context<Self>) -> Menu {
        let mut menu = Menu::new()
            .when(self.can_edit_channel(id), |menu| menu.item(
                MenuItem::new(t("channelPane.edit"), cx.listener(move |this, _, _, cx| this.open_channel_settings(id, cx))).icon("pencil"),
            ))
            .when(self.can_delete_channel(id), |menu| menu.item(
                MenuItem::new(t("channelPane.delete"), cx.listener(move |this, _, _, cx| this.open_delete_channel(id, cx))).icon("trash-2").destructive(),
            ));
        let (Some(snapshot), Some(source)) = (self.focused_snapshot(), self.remote_channel(id)) else { return menu };
        if source.can_edit != Some(true) {
            return menu;
        }
        let parent = self.channel(id).parent;
        let previous = self.channels[..id].iter().rfind(|channel| channel.parent == parent);
        let next = self.channels[id + 1..].iter().find(|channel| channel.parent == parent);
        let parent = parent.and_then(|parent| self.remote_channel(parent));
        let previous = previous.and_then(|channel| self.remote_channel(channel.id));
        let next = next.and_then(|channel| self.remote_channel(channel.id));
        let placements = [
            (t("channelPane.moveUp"), "arrow-up", previous, Placement::Before),
            (t("channelPane.moveDown"), "arrow-down", next, Placement::After),
            (t("native.channels.moveIntoChannelAbove"), "arrow-down-left", previous, Placement::Inside),
            (t("native.channels.moveOutOfParentChannel"), "arrow-right", parent, Placement::After),
        ];
        menu = menu.separator();
        for (label, icon, target, placement) in placements {
            let Some(target) = target.filter(|target| placement.allowed(snapshot, source, target)) else { continue };
            let (source, target) = (source.id.clone(), target.id.clone());
            menu = menu.item(MenuItem::new(label, cx.listener(move |this, _, _, cx| {
                this.place_channel(&source, &target, placement, cx);
            })).icon(icon).disabled(self.channel_order.busy()));
        }
        menu
    }

    fn place_channel(&mut self, source: &str, target: &str, placement: Placement, cx: &mut Context<Self>) {
        let Some(snapshot) = self.focused_snapshot() else { return };
        let (Some(source), Some(target)) = (snapshot.channel(source), snapshot.channel(target)) else { return };
        if !placement.allowed(snapshot, source, target) {
            return;
        }
        let parent = placement.parent(target).map(str::to_owned);
        let mut payload = json!({ "channelId": source.id, "targetId": target.id, "placement": placement.name() });
        // The API uses an omitted parent to require the channels to still be siblings.
        if parent != source.parent_id {
            payload["parentId"] = json!(parent);
        }
        self.run_settings(SettingsScope::ChannelOrder, move |session, _| async move {
            session.patch_json::<Value>("/api/v1/channels/order", &payload).await
        }, move |app, _, _| {
            if let Some(index) = parent.and_then(|id| app.channels.iter().position(|c| c.remote_id.as_deref() == Some(id.as_str()))) {
                app.collapsed.remove(&index);
            }
        }, cx);
    }

    fn members_beneath(&self, id: usize) -> Vec<&Member> {
        let mut found: Vec<&Member> = self.channel(id).members.iter().collect();
        for child in self.channels.iter().filter(|c| c.parent == Some(id)) {
            found.extend(self.members_beneath(child.id));
        }
        found
    }

    fn member_row(&self, channel: usize, index: usize, member: &Member, cx: &mut Context<Self>) -> impl IntoElement {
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

        let menu = if let Some(account) = &member.account_id {
            self.person_menu(account, &member.name, member.connection_id.as_deref(), cx)
        } else {
            roles_menu([member.role.as_deref().unwrap_or(t("native.channels.member"))])
                .when_some(CONTACTS.iter().position(|contact| contact.name == member.name.as_ref()), |menu, index| {
                    menu.item(MenuItem::new(t("native.channels.directMessage"), cx.listener(move |app, _, _, cx| app.show_room(RoomView::Contact(index), cx)))
                        .icon("message-circle"))
                })
        };
        let menu_id = member.connection_id.as_ref().map_or_else(|| format!("member-menu-{channel}-{index}"), |id| format!("member-menu-{id}"));
        let row = ContextMenu::new(menu_id)
            .open_on_click(true)
            .menu(menu)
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
            .child(self.account_avatar(&member.name, member.account_id.as_deref(), 32., cx).speaking(member.speaking).afk(member.afk.is_some()))
            .child(details)
            .when(!states.is_empty(), |this| this.child(div().flex().flex_none().gap(px(4.)).children(states)));
        self.member_drag_row(row, channel, member)
    }

    /// What the channel list shows when there are no channels to draw: no servers yet, or the
    /// focused server's connection state.
    fn channel_pane_status(&self) -> Div {
        use korero_client::Phase;
        let live = self.live.as_ref();
        let server = live.and_then(|live| live.servers.get(self.focused_server));
        let message: SharedString = match (server, self.focused_phase()) {
            (Some(_), Some(Phase::Online)) => t("native.channels.thisServerHasNoChannels").into(),
            (Some(server), _) if !server.idle() => server.status().unwrap_or_else(|| t("native.channels.connecting").into()),
            _ => t("channelPane.connectToView").into(),
        };
        div().pt(px(4.)).child(ui::hint_text(message))
    }

    /// `VoiceToolbar.svelte`: mic, deafen and AFK controls.
    /// Shown whenever a server is focused; the presence controls are disabled until it's
    /// connected. The device dropdowns work regardless, like `QuickAudio`.
    pub fn voice_toolbar(&mut self, cx: &mut Context<Self>) -> Div {
        // Mute, deafen and AFK act on the voice connection, so they're inert outside voice. The
        // device menus beside mute and deafen stay usable.
        let enabled = (self.live.is_none() || self.focused_snapshot().is_some()) && self.voice_channel.is_some();
        // A disabled control: dimmed and inert, like `<Button disabled>`.
        let gate = |button: gpui::Stateful<Div>, listener: Box<dyn Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App)>| {
            if enabled { button.on_click(listener) } else { button.opacity(0.5).cursor_default() }
        };
        let open = self.voice_menu;
        let chevron = |id: &'static str, menu: VoiceMenu, clickable: bool, cx: &mut Context<Self>| {
            let button = ui::button(id, Variant::Outline, Size::Icon)
                .w(px(22.))
                .ml(px(-1.))
                .rounded_l(px(0.))
                .when(open == Some(menu), |button| button.bg(control_selected()))
                .child(ui::icon("chevron-down", 14., foreground()));
            if clickable {
                button.on_click(cx.listener(move |this, _, _, cx| this.toggle_voice_menu(menu, cx)))
            } else {
                button.opacity(0.5).cursor_default()
            }
        };
        let close = {
            let app = cx.weak_entity();
            move |_: &mut gpui::Window, cx: &mut gpui::App| {
                let _ = app.update(cx, |app, cx| app.close_voice_menu(cx));
            }
        };
        let popover = |id: &'static str, trigger: gpui::Stateful<Div>, content: Option<AnyElement>, width: f32| {
            Popover::new(id, trigger).side(Side::BelowStart).width(px(width)).content(content).on_close(close.clone())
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

        // Without talk power the microphone reads as muted and can't be unmuted until a
        // moderator grants it.
        let cannot_talk = self.cannot_talk();
        let mic_button = ui::button("voice-mic", Variant::Outline, Size::Icon).child(ui::icon(
            if self.muted || cannot_talk { "mic-off" } else { "mic" },
            18.,
            if cannot_talk { warning() } else if self.muted { destructive() } else { foreground() },
        ));
        let mic = active_off(
            if cannot_talk {
                mic_button.tooltip(Tooltip::text(t("voice.cannotTalk"))).opacity(0.5).cursor_default()
            } else {
                gate(mic_button, Box::new(cx.listener(|this, _, _, cx| this.toggle_mute(cx))))
            },
            self.muted || cannot_talk,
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
        let quick_audio = |this: &mut Self, input: bool, cx: &mut Context<Self>| {
            (open == Some(if input { VoiceMenu::Input } else { VoiceMenu::Output })).then(|| this.quick_audio(input, cx).into_any_element())
        };
        let (mic_menu, deafen_menu) = (quick_audio(self, true, cx), quick_audio(self, false, cx));
        let split = |main: gpui::Stateful<Div>, menu: AnyElement| {
            div().flex().flex_none().items_center().child(main.rounded_r(px(0.))).child(menu)
        };
        let mic = split(mic, popover("voice-mic-popover", chevron("voice-mic-menu", VoiceMenu::Input, true, cx), mic_menu, 256.).into_any_element());
        let deafen = split(
            deafen,
            popover("voice-deafen-popover", chevron("voice-deafen-menu", VoiceMenu::Output, true, cx), deafen_menu, 256.).into_any_element(),
        );

        // `VoiceToolbar.svelte`'s talk request: shown only where the channel needs talk power.
        let talk = self.cannot_talk().then(|| {
            let requested = self.talk_requested();
            let main = gate(
                ui::button("voice-talk", Variant::Outline, Size::Icon)
                    .when(requested, |this| this.border_color(primary()).bg(control_selected()))
                    .tooltip(Tooltip::text(if requested { t("voice.cancelTalkRequest") } else { t("voice.requestTalk") }))
                    .child(ui::icon("hand", 16., foreground())),
                Box::new(cx.listener(move |this, _, _, cx| this.request_talk(None, requested, cx))),
            );
            if requested {
                main.into_any_element()
            } else {
                let menu = (open == Some(VoiceMenu::Talk) && enabled).then(|| self.talk_menu(cx).into_any_element());
                split(main, popover("voice-talk-popover", chevron("voice-talk-menu", VoiceMenu::Talk, enabled, cx), menu, 240.).into_any_element())
                    .into_any_element()
            }
        });

        let afk_main = gate(
            ui::button("voice-afk", Variant::Outline, Size::Default)
                .when(self.afk, |this| this.border_color(primary()).bg(control_selected()))
                .child(if self.afk { t("voice.afkAway") } else { "AFK" }),
            Box::new(cx.listener(|this, _, _, cx| this.toggle_afk(cx))),
        );
        let afk_menu = (open == Some(VoiceMenu::Afk) && enabled).then(|| self.afk_menu(cx).into_any_element());
        let afk = split(afk_main, popover("voice-afk-popover", chevron("voice-afk-menu", VoiceMenu::Afk, enabled, cx), afk_menu, 220.).into_any_element());

        // The always-on-top call window (`CallPictureInPicture.svelte`).
        let popped_out = self.call_window.is_open();
        let pop_out = gate(
            ui::button("voice-pop-out", Variant::Outline, Size::Icon)
                .when(popped_out, |this| this.border_color(primary()).bg(control_selected()))
                .tooltip(Tooltip::text(if popped_out { t("native.channels.closeCallWindow") } else { t("native.channels.popOutCall") }))
                .child(ui::icon("picture-in-picture-2", 16., foreground())),
            Box::new(cx.listener(move |this, _, window, cx| {
                if popped_out { this.close_call_window(cx) } else { this.pop_out_call(window, cx) }
            })),
        );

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
            .child(mic)
            .children(talk)
            .child(deafen)
            .child(afk)
            .child(pop_out)
    }

    fn toggle_voice_menu(&mut self, menu: VoiceMenu, cx: &mut Context<Self>) {
        self.voice_menu = if self.voice_menu == Some(menu) { None } else { Some(menu) };
        // `QuickAudio` refreshes the device list each time it opens.
        if matches!(self.voice_menu, Some(VoiceMenu::Input | VoiceMenu::Output)) {
            self.load_devices(cx);
        }
        cx.notify();
    }

    fn close_voice_menu(&mut self, cx: &mut Context<Self>) {
        if self.voice_menu.take().is_some() {
            cx.notify();
        }
    }

    /// `QuickAudio.svelte`: the device and level for one direction, and a link to Audio settings.
    fn quick_audio(&mut self, input: bool, cx: &mut Context<Self>) -> Div {
        let level = if input { (SliderKind::InputLevel, t("native.channels.inputLevel")) } else { (SliderKind::OutputLevel, t("native.channels.outputLevel")) };
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(12.))
            .text_size(text_small())
            .child(self.device_field(input, cx))
            .child(self.slider_control(level.0, level.1, cx))
            .when(!crate::state::voice::AVAILABLE, |this| this.child(ui::hint_text(t("native.channels.thisBuildHasNoVoice"))))
            .child(
                div()
                    .id(if input { "voice-mic-settings" } else { "voice-deafen-settings" })
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .text_color(foreground())
                    .hover(|s| s.text_color(primary()))
                    .child(ui::icon("settings-2", 15., muted_foreground()))
                    .child(t("native.channels.audioSettings"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.voice_menu = None;
                        this.go(Route::Settings(SettingsPage::Audio), cx);
                    })),
            )
    }

    /// The talk request dropdown: ask with a message.
    fn talk_menu(&mut self, cx: &mut Context<Self>) -> Div {
        div().flex().flex_col().p(space::XS).text_size(text_small()).child(
            div()
                .id("voice-talk-message")
                .flex()
                .items_center()
                .gap(space::MD)
                .px(space::MD)
                .py(space::SM)
                .rounded(radius_md())
                .cursor_pointer()
                .hover(|s| s.bg(control_hover()))
                .child(ui::icon("pencil", 14., muted_foreground()))
                .child(div().flex_1().min_w_0().truncate().child(t("voice.requestTalkWithMessage")))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.voice_menu = None;
                    this.set_field(crate::app::TextField::TalkMessage, String::new());
                    this.active_field = Some(crate::app::TextField::TalkMessage);
                    this.open_modal(Modal::TalkRequest, cx)
                })),
        )
    }

    /// The AFK dropdown: go AFK with a preset message, write your own, or clear it.
    fn afk_menu(&mut self, cx: &mut Context<Self>) -> Div {
        let current = self.focused_snapshot().and_then(|s| s.me()).filter(|m| m.afk).map(|m| m.afk_message.clone().unwrap_or_default());
        let row = |id: SharedString, icon: &'static str, label: SharedString, checked: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(space::MD)
                .px(space::MD)
                .py(space::SM)
                .rounded(radius_md())
                .cursor_pointer()
                .hover(|s| s.bg(control_hover()))
                .child(ui::icon(icon, 14., muted_foreground()))
                .child(div().flex_1().min_w_0().truncate().child(label))
                .when(checked, |this| this.child(ui::icon("check", 14., foreground())))
        };
        let presets = AFK_PRESETS.iter().map(|key| {
            let preset = t(key);
            let checked = current.as_deref() == Some(preset);
            row(SharedString::from(format!("afk-preset-{key}")), "moon", preset.into(), checked).on_click(cx.listener(move |this, _, _, cx| {
                this.voice_menu = None;
                this.go_afk_with(preset, cx);
            }))
        });
        div()
            .flex()
            .flex_col()
            .p(space::XS)
            .text_size(text_small())
            .child(
                div()
                    .px(space::MD)
                    .pt(space::SM)
                    .pb(space::XXS)
                    .text_size(text_caption())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(muted_foreground())
                    .child(t("native.channels.goAfkWithMessage")),
            )
            .children(presets)
            .child(div().flex_none().my(space::XS).h(px(1.)).bg(border()))
            .child(row("afk-custom".into(), "pencil", t("native.channels.customMessage").into(), false).on_click(cx.listener(|this, _, _, cx| {
                let current = this.focused_snapshot().and_then(|s| s.me()).and_then(|m| m.afk_message.clone()).unwrap_or_default();
                this.voice_menu = None;
                this.set_field(crate::app::TextField::AfkMessage, current);
                this.active_field = Some(crate::app::TextField::AfkMessage);
                this.open_modal(Modal::AfkMessage, cx)
            })))
            .when(current.as_deref().is_some_and(|m| !m.is_empty()), |this| {
                this.child(row("afk-clear".into(), "x", t("native.channels.clearMessage").into(), false).on_click(cx.listener(|this, _, _, cx| {
                    this.voice_menu = None;
                    this.go_afk_with("", cx);
                })))
            })
    }
}

/// Ready-made AFK messages, so going away with a reason is one click.
/// Translation keys for the AFK message presets.
const AFK_PRESETS: [&str; 5] = [
    "native.channels.afkPresets.beRightBack",
    "native.channels.afkPresets.grabbingFood",
    "native.channels.afkPresets.onCall",
    "native.channels.afkPresets.inMeeting",
    "native.channels.afkPresets.steppedAway",
];
