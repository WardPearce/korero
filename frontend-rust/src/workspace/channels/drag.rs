use std::{cell::Cell, rc::Rc};

use gpui::{canvas, div, prelude::*, px, App, Bounds, Context, CursorStyle, Div, Pixels, SharedString, Stateful, Window};
use korero_client::{Channel, Origin, Snapshot};
use serde_json::json;

use crate::{app::KoreroApp, components::ContextMenu, data::Member, theme::*};

use super::Placement;

enum DraggedRow {
    Channel(String),
    Member { channel: String, connection: String },
}

struct ChannelDrag {
    origin: Origin,
    viewer: String,
    row: DraggedRow,
}

enum ChannelDrop<'a> {
    Arrange(&'a str, Placement),
    Join,
    MoveMember(&'a str),
}

/// The floating label under the pointer while a row is dragged.
pub(in crate::workspace) struct DragLabel(pub SharedString);

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().max_w(px(220.)).truncate().px(space::MD).py(space::SM)
            .bg(popover()).border_1().border_color(primary()).rounded(radius_sm())
            .shadow(shadow_floating()).text_size(text_small()).text_color(foreground())
            .child(self.0.clone())
    }
}

fn draggable<E: StatefulInteractiveElement + Styled>(row: E, drag: ChannelDrag, label: SharedString) -> E {
    row.cursor(CursorStyle::OpenHand).on_drag(drag, move |_, _, _, cx: &mut App| cx.new(|_| DragLabel(label.clone())))
}

fn arrangement(snapshot: &Snapshot, source: &Channel, target: &Channel, y: Pixels, height: Pixels) -> Option<Placement> {
    let half = if y < height / 2. { Placement::Before } else { Placement::After };
    if source.can_reparent.is_none() {
        return half.allowed(snapshot, source, target).then_some(half);
    }
    let edge = px(10.).min(height / 4.);
    let zones = if y < edge || y >= height - edge { [half, Placement::Inside] } else { [Placement::Inside, half] };
    zones.into_iter().find(|placement| placement.allowed(snapshot, source, target))
}

fn member_is_movable(snapshot: &Snapshot, source: &Channel, connection: &str) -> bool {
    if connection == snapshot.connection_id {
        return snapshot.channel_id.as_deref() == Some(&source.id);
    }
    source.can_move == Some(true) && snapshot.members_in(&source.id).iter()
        .any(|member| member.connection_id == connection && member.account_id != snapshot.account.id)
}

fn member_destination(target: &Channel) -> bool {
    target.can_move == Some(true) && !target.needs_password()
}

impl KoreroApp {
    pub(super) fn channel_drag_row(&self, row: Stateful<Div>, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let Some(server) = self.focused_live() else { return row };
        let Some(snapshot) = server.snapshot() else { return row };
        let Some(channel) = self.remote_channel(index) else { return row };
        let target = channel.id.clone();
        let row = row.when(channel.can_edit == Some(true) && !self.channel_order.busy(), |row| {
            draggable(row, ChannelDrag { origin: server.saved.origin.clone(), viewer: snapshot.connection_id.clone(), row: DraggedRow::Channel(target.clone()) },
                self.channel(index).name.clone())
        });

        let area = Rc::new(Cell::new(Bounds::default()));
        let measured = area.clone();
        let hover_area = area.clone();
        let hover_target = target.clone();
        let app = cx.weak_entity();
        let color = primary();
        row.child(div().id("channel-drop").absolute().inset_0().rounded(radius_md())
            .child(canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {}).absolute().inset_0())
            .drag_over(move |style, drag: &ChannelDrag, window, cx| {
                let bounds = hover_area.get();
                let action = app.read_with(cx, |app, _| {
                    app.channel_drop(drag, &hover_target, window.mouse_position().y - bounds.top(), bounds.size.height)
                }).ok().flatten();
                match action {
                    Some(ChannelDrop::Arrange(_, Placement::Before)) => style.border_t_2().border_color(color),
                    Some(ChannelDrop::Arrange(_, Placement::After)) => style.border_b_2().border_color(color),
                    Some(_) => style.border_2().border_color(color).bg(color.opacity(0.14)),
                    None => style,
                }
            })
            .on_drop(cx.listener(move |app, drag: &ChannelDrag, window, cx| {
                let bounds = area.get();
                match app.channel_drop(drag, &target, window.mouse_position().y - bounds.top(), bounds.size.height) {
                    Some(ChannelDrop::Arrange(source, placement)) => app.place_channel(source, &target, placement, cx),
                    Some(ChannelDrop::Join) => {
                        if let Some(index) = app.channels.iter().position(|channel| channel.remote_id.as_deref() == Some(&target)) {
                            app.join_voice(index, None, cx);
                        }
                    }
                    Some(ChannelDrop::MoveMember(connection)) => app.member_request("channel.move", json!({ "channelId": target, "connectionId": connection }), false, cx),
                    None => {}
                }
            })))
    }

    pub(super) fn member_drag_row(&self, row: ContextMenu, index: usize, member: &Member) -> ContextMenu {
        let Some(server) = self.focused_live() else { return row };
        let Some(snapshot) = server.snapshot() else { return row };
        let (Some(channel), Some(connection)) = (self.remote_channel(index), &member.connection_id) else { return row };
        if !member_is_movable(snapshot, channel, connection) || (self.members.action.busy() && *connection != snapshot.connection_id) {
            return row;
        }
        draggable(row, ChannelDrag {
            origin: server.saved.origin.clone(),
            viewer: snapshot.connection_id.clone(),
            row: DraggedRow::Member { channel: channel.id.clone(), connection: connection.clone() },
        }, member.name.clone())
    }

    fn channel_drop<'a>(&self, drag: &'a ChannelDrag, target: &str, y: Pixels, height: Pixels) -> Option<ChannelDrop<'a>> {
        let server = self.focused_live().filter(|server| server.saved.origin == drag.origin)?;
        let snapshot = server.snapshot().filter(|snapshot| snapshot.connection_id == drag.viewer)?;
        let target = snapshot.channel(target)?;
        match &drag.row {
            DraggedRow::Channel(source) if !self.channel_order.busy() => {
                arrangement(snapshot, snapshot.channel(source)?, target, y, height).map(|placement| ChannelDrop::Arrange(source, placement))
            }
            DraggedRow::Member { channel, connection } if *channel != target.id => {
                if !member_is_movable(snapshot, snapshot.channel(channel)?, connection) {
                    return None;
                }
                if *connection == snapshot.connection_id {
                    Some(ChannelDrop::Join)
                } else {
                    (!self.members.action.busy() && member_destination(target)).then_some(ChannelDrop::MoveMember(connection))
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Snapshot {
        serde_json::from_value(json!({
            "connectionId": "self", "channelId": "a",
            "account": { "id": "me", "displayName": "Me", "role": "member" },
            "channels": [
                { "id": "a", "name": "a", "canEdit": true, "canReparent": true, "canMove": true },
                { "id": "b", "name": "b", "canEdit": true, "canMove": true, "passwordRequired": true, "passwordUsed": false },
                { "id": "child", "name": "child", "parentId": "a", "canEdit": true },
                { "id": "denied", "name": "denied", "canEdit": false }
            ],
            "members": [
                { "connectionId": "self", "accountId": "me", "displayName": "Me" },
                { "connectionId": "self-other-device", "accountId": "me", "displayName": "Me" },
                { "connectionId": "peer", "accountId": "someone", "displayName": "Peer" }
            ]
        })).unwrap()
    }

    #[test]
    fn drag_edges_reorder_and_middle_nests_when_allowed() {
        let snapshot = snapshot();
        let source = snapshot.channel("a").unwrap();
        let target = snapshot.channel("b").unwrap();
        let placement = |target, y| arrangement(&snapshot, source, target, px(y), px(44.));
        assert!(matches!(placement(target, 3.), Some(Placement::Before)));
        assert!(matches!(placement(target, 20.), Some(Placement::Inside)));
        assert!(matches!(placement(target, 43.), Some(Placement::After)));
        assert!(placement(snapshot.channel("child").unwrap(), 20.).is_none());
        assert!(placement(snapshot.channel("denied").unwrap(), 3.).is_none());
    }

    #[test]
    fn voice_member_drags_respect_password_and_source_permissions() {
        let snapshot = snapshot();
        let mut source = snapshot.channel("a").unwrap().clone();
        let mut target = snapshot.channel("b").unwrap().clone();
        assert!(member_is_movable(&snapshot, &source, "peer"));
        assert!(!member_is_movable(&snapshot, &source, "self-other-device"));
        assert!(!member_destination(&target));
        target.password_used = Some(true);
        assert!(member_destination(&target));
        target.can_move = Some(false);
        assert!(!member_destination(&target));
        source.can_move = Some(false);
        assert!(!member_is_movable(&snapshot, &source, "peer"));
        assert!(member_is_movable(&snapshot, &source, "self"));
    }
}
