//! The person menu used by voice rows and chat authors.

use crate::i18n::{t, t_with};
use std::time::Duration;

use gpui::{div, prelude::*, AnyElement, Context, SharedString, Task};
use korero_client::{Channel, Member, Origin, Presence, Snapshot};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::app::{KoreroApp, Modal, TextField};
use crate::components::{Button, DialogActions, Field, Hint, Menu, MenuItem, Select};
use crate::state::notifications::preferences::MutedPoker;
use crate::theme::{space, text_small};
use crate::ui;

use super::pokes::{poke_availability, PokeAvailability};
use super::settings_support::{SettingsAction, SettingsScope, BAN_LENGTHS};

const OWNER_ROLE: &str = "00000000-0000-4000-8000-000000000104";

#[derive(Default)]
pub(crate) struct MemberUi {
    pub(crate) action: SettingsAction,
    dialog: Option<MemberDialog>,
    refresh: Option<Task<()>>,
}

#[derive(Clone)]
struct Target {
    origin: Origin,
    viewer: String,
    account: String,
    name: String,
    connection: Option<String>,
}

struct Person<'a> {
    snapshot: &'a Snapshot,
    account: &'a str,
    presence: Option<&'a Presence>,
    voice: Option<(&'a Channel, &'a Member)>,
}

impl<'a> Person<'a> {
    fn own(&self) -> bool {
        self.account == self.snapshot.account.id
    }

    fn roles(&self) -> &'a [String] {
        if let Some((_, member)) = self.voice {
            member.held_roles()
        } else if self.own() {
            let own = &self.snapshot.account;
            if own.roles.is_empty() { std::slice::from_ref(&own.role) } else { &own.roles }
        } else {
            self.presence.map_or(&[], |peer| &peer.roles)
        }
    }

    fn badge(&self) -> Option<&'a str> {
        if let Some((_, member)) = self.voice {
            member.badge.as_deref()
        } else if self.own() {
            self.snapshot.account.badge.as_deref()
        } else {
            self.presence.and_then(|peer| peer.badge.as_deref())
        }
    }

    fn outranked(&self) -> bool {
        !self.own() && self.roles().first().map_or_else(
            || !self.snapshot.lower_roles.is_empty(),
            |role| self.snapshot.lower_roles.contains(role),
        )
    }

    fn can_badge(&self) -> bool {
        let account = &self.snapshot.account;
        self.snapshot.has_permission("manageRoles") && (account.role == OWNER_ROLE || self.outranked())
    }

    fn can_kick(&self) -> bool {
        self.voice.is_some() && self.outranked() && self.snapshot.has_permission("kick")
    }

    fn can_ban(&self) -> bool {
        self.outranked() && self.snapshot.has_permission("ban")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DialogKind { Name, Badge, Kick, Ban, Info }

impl DialogKind {
    fn field(self) -> Option<TextField> {
        match self {
            Self::Name => Some(TextField::MemberName),
            Self::Badge => Some(TextField::MemberBadge),
            _ => None,
        }
    }

    fn allowed(self, person: &Person) -> bool {
        match self {
            Self::Name => person.own(),
            Self::Badge => person.can_badge(),
            Self::Kick => person.can_kick(),
            Self::Ban => person.can_ban(),
            Self::Info => person.voice.is_some(),
        }
    }
}

struct MemberDialog {
    kind: DialogKind,
    target: Target,
    ban_length: usize,
    connection: Option<ConnectionDetails>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionDetails {
    display_name: String,
    channel_name: Option<String>,
    connected_seconds: u64,
    latency_ms: Option<f64>,
}

impl KoreroApp {
    pub(crate) fn message_sender_menu(&self, account: &str, name: &str, cx: &mut Context<Self>) -> Menu {
        self.person_menu(account, name, None, cx)
    }

    pub(super) fn person_menu(&self, account: &str, name: &str, connection: Option<&str>, cx: &mut Context<Self>) -> Menu {
        let Some(server) = self.focused_live() else { return Menu::new() };
        let Some(snapshot) = server.snapshot() else { return Menu::new() };
        let person = find_person(snapshot, account, connection);
        let target = Target {
            origin: server.saved.origin.clone(), viewer: snapshot.connection_id.clone(), account: account.to_owned(), name: name.to_owned(),
            connection: person.voice.map(|(_, member)| member.connection_id.clone()),
        };
        let busy = self.members.action.busy();
        let dialog_item = |label, icon, kind| {
            let target = target.clone();
            MenuItem::new(label, cx.listener(move |app, _, _, cx| app.open_member_dialog(target.clone(), kind, cx)))
                .icon(icon).disabled(busy)
        };
        let request_item = |label: String, icon: &'static str, kind: &'static str, payload: Value| {
            let target = target.clone();
            MenuItem::new(label, cx.listener(move |app, _, _, cx| {
                if app.member_target(&target).is_some() {
                    app.member_request(kind, payload.clone(), false, cx);
                }
            })).icon(icon).disabled(busy)
        };

        let mut menu = roles_menu(person.roles().iter().map(|id| snapshot.role_name(id).unwrap_or(t("native.members.unknownRole"))));
        let origin = &server.saved.origin;
        if !person.own() && snapshot.direct_messages.is_some() {
            let recipient = target.clone();
            menu = menu.item(MenuItem::new(t("member.directMessage"), cx.listener(move |app, _, _, cx| {
                app.open_direct_peer(&recipient.origin, &recipient.account, &recipient.name, cx);
            })).icon("message-circle"));
        }
        match poke_availability(snapshot, account) {
            PokeAvailability::Available => {
                let wait = self.poke_cooldown(origin);
                let quick = self.poke_target(origin, account, name);
                let with_message = quick.clone();
                menu = menu.item(MenuItem::new(if wait > 0 { t_with("member.pokeWait", &[("seconds", &wait)]) } else { t("member.poke").into() }, cx.listener(move |app, _, _, cx| {
                    if let Some(target) = quick.clone() {
                        app.quick_poke(target, cx);
                    }
                })).icon("bell-ring").disabled(wait > 0))
                    .item(MenuItem::new(t("member.pokeWithMessage"), cx.listener(move |app, _, _, cx| {
                        if let Some(target) = with_message.clone() {
                            app.show_poke_dialog(target, cx);
                        }
                    })).icon("bell-ring").disabled(wait > 0));
            }
            PokeAvailability::Offline => menu = menu.item(MenuItem::inert(t("member.pokeOffline")).icon("bell-ring")),
            PokeAvailability::Unavailable => {}
        }
        if !person.own() && !server.saved.server_id.is_empty() && snapshot.poke_max_length.unwrap_or_default() > 0 {
            let peer = MutedPoker { server_id: server.saved.server_id.clone(), account_id: account.to_owned(), display_name: name.to_owned() };
            let muted = self.pokes_muted(&peer.server_id, account);
            menu = menu.item(MenuItem::new(if muted { t("member.unmutePokes") } else { t("member.mutePokes") }, cx.listener(move |app, _, _, cx| {
                if muted {
                    app.unmute_pokes(&peer.server_id, &peer.account_id, cx);
                } else {
                    app.mute_pokes(peer.clone(), cx);
                }
            })).icon("bell-off"));
        }
        if person.own() {
            menu = menu.item(dialog_item(t("member.nameTitle"), "pencil", DialogKind::Name));
        } else if crate::state::voice::AVAILABLE {
            let target = target.clone();
            menu = menu.item(MenuItem::new(t("member.volume"), cx.listener(move |app, _, _, cx| {
                if app.member_target(&target).is_some() {
                    app.open_member_volume(target.account.clone(), target.name.clone(), cx);
                }
            })).icon("volume-2"));
        }
        if person.voice.is_some() {
            menu = menu.item(dialog_item(t("member.connectionInfo"), "info", DialogKind::Info));
        }
        if person.can_badge() {
            let label = if person.badge().is_some() { t("native.members.editBadge") } else { t("native.members.setBadge") };
            menu = menu.separator().item(dialog_item(label, "pencil", DialogKind::Badge));
        }
        if person.outranked() && !person.roles().is_empty() && !snapshot.assignable_roles.is_empty() {
            let mut roles = Menu::new();
            for role in &snapshot.assignable_roles {
                let held = person.roles().contains(role);
                roles = roles.item(request_item(
                    snapshot.role_name(role).unwrap_or(t("native.members.unknownRole")).to_owned(),
                    "shield-check",
                    if held { "role.remove" } else { "role.add" },
                    json!({ "accountId": account, "role": role }),
                ).checked(held).keep_open());
            }
            menu = menu.separator().submenu(t("native.members.manageRoles"), roles);
        }
        let mut moderation = Menu::new();
        if let Some((channel, member)) = person.voice.filter(|_| person.outranked()) {
            let connection = &member.connection_id;
            if channel.can_mute == Some(true) {
                moderation = moderation.item(request_item(
                    if member.admin_muted { t("member.serverUnmute") } else { t("member.serverMute") }.into(), "mic-off", "moderation.mute",
                    json!({ "connectionId": connection, "muted": !member.admin_muted }),
                )).item(request_item(
                    if member.admin_deafened { t("member.serverUndeafen") } else { t("member.serverDeafen") }.into(), "headphone-off", "moderation.deafen",
                    json!({ "connectionId": connection, "deafened": !member.admin_deafened }),
                ));
                if !member.afk {
                    moderation = moderation.item(request_item(t("native.members.markAfk").into(), "clock", "moderation.afk", json!({ "connectionId": connection })));
                }
            }
            if channel.can_grant_talk == Some(true) {
                if member.talk_granted.is_some() {
                    moderation = moderation.item(request_item(t("member.revokeTalk").into(), "megaphone", "talk.revoke", json!({ "connectionId": connection })));
                } else if member.can_talk == Some(false) {
                    let mut durations = Menu::new();
                    for (label, seconds) in [(t("member.grantTalkUntilLeave"), None), (t("native.members.n5Minutes"), Some(300)), (t("native.members.n15Minutes"), Some(900)), (t("native.members.n1Hour"), Some(3600))] {
                        durations = durations.item(request_item(label.into(), "megaphone", "talk.grant",
                            json!({ "connectionId": connection, "expiresInSeconds": seconds })));
                    }
                    moderation = moderation.submenu(t("member.grantTalk"), durations);
                }
                if member.talk_request.is_some() {
                    moderation = moderation.item(request_item(t("native.members.dismissTalkRequest").into(), "hand", "talk.dismissRequest", json!({ "connectionId": connection })));
                }
            }
        }
        if person.can_kick() {
            moderation = moderation.item(dialog_item(t("native.members.kickFromServer"), "log-out", DialogKind::Kick));
        }
        if person.can_ban() {
            moderation = moderation.item(dialog_item(t("native.members.banFromServer"), "ban", DialogKind::Ban).destructive());
        }
        menu.group(t("member.moderation"), moderation)
    }

    fn member_target<'a>(&'a self, target: &'a Target) -> Option<Person<'a>> {
        let server = self.focused_live().filter(|server| server.saved.origin == target.origin)?;
        let snapshot = server.snapshot().filter(|snapshot| snapshot.connection_id == target.viewer)?;
        Some(find_person(snapshot, &target.account, target.connection.as_deref()))
    }

    fn open_member_dialog(&mut self, target: Target, kind: DialogKind, cx: &mut Context<Self>) {
        let Some(person) = self.member_target(&target).filter(|person| kind.allowed(person)) else { return };
        let draft = match kind {
            DialogKind::Name => person.snapshot.account.display_name.clone(),
            DialogKind::Badge => person.badge().unwrap_or_default().to_owned(),
            _ => String::new(),
        };
        self.members.action = SettingsAction::default();
        self.active_field = kind.field();
        if let Some(field) = kind.field() {
            self.set_field(field, draft);
        }
        self.members.dialog = Some(MemberDialog { kind, target, ban_length: 0, connection: None });
        self.open_modal(Modal::MemberAction, cx);
        if kind == DialogKind::Info {
            self.refresh_member_connection(cx);
            let executor = cx.background_executor().clone();
            self.members.refresh = Some(cx.spawn(async move |app, cx| loop {
                executor.timer(Duration::from_secs(5)).await;
                if app.update(cx, |app, cx| app.refresh_member_connection(cx)).is_err() {
                    break;
                }
            }));
        }
    }

    pub(crate) fn clear_member_dialog(&mut self) {
        let Some(dialog) = self.members.dialog.take() else { return };
        self.members.refresh = None;
        self.members.action = SettingsAction::default();
        if let Some(field) = dialog.kind.field() {
            self.form.remove(&field);
            if self.active_field == Some(field) {
                self.active_field = None;
                self.selected_all = None;
            }
        }
    }

    fn refresh_member_connection(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.members.dialog.as_ref().filter(|dialog| dialog.kind == DialogKind::Info) else { return };
        if self.member_target(&dialog.target).is_none() {
            self.settings_error(SettingsScope::Member, t("native.members.thisConnectionIsNoLonger"), cx);
            return;
        }
        let Some(connection) = &dialog.target.connection else { return };
        let path = format!("/api/v1/connections/{connection}");
        self.run_settings(SettingsScope::Member, move |session, _| async move { session.get_json::<ConnectionDetails>(&path).await },
            |app, details, _| {
                if let Some(dialog) = &mut app.members.dialog {
                    dialog.connection = Some(details);
                }
            }, cx);
    }

    pub(crate) fn submit_member_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = &self.members.dialog else { return };
        if self.members.action.busy() {
            return;
        }
        let target = dialog.target.clone();
        if self.member_target(&target).is_none_or(|person| !dialog.kind.allowed(&person)) {
            self.settings_error(SettingsScope::Member, t("native.members.thisActionIsNoLonger"), cx);
            return;
        }
        let Some(dialog) = &self.members.dialog else { return };
        match dialog.kind {
            DialogKind::Name => {
                let name = self.field_text(TextField::MemberName).trim().to_owned();
                if name.is_empty() {
                    self.settings_error(SettingsScope::Member, t("native.members.enterDisplayName"), cx);
                    return;
                }
                self.run_settings(SettingsScope::Member, move |session, _| async move {
                    let token = session.tokens().access_token().await?;
                    session.http().update_account(&token, &name).await
                }, |app, _, cx| app.close_modal(cx), cx);
            }
            DialogKind::Badge => {
                let badge = self.field_text(TextField::MemberBadge);
                let badge = badge.trim();
                let payload = json!({ "accountId": target.account, "badge": (!badge.is_empty()).then_some(badge) });
                self.run_settings(SettingsScope::Member, move |session, _| async move {
                    session.patch_json::<Value>("/api/v1/admin/badges", &payload).await
                }, |app, _, cx| app.close_modal(cx), cx);
            }
            DialogKind::Kick => self.member_request("moderation.kick", json!({ "accountId": target.account }), true, cx),
            DialogKind::Ban => {
                let mut payload = json!({ "accountId": target.account });
                if let Some(seconds) = BAN_LENGTHS[dialog.ban_length].1 {
                    payload["expiresInSeconds"] = json!(seconds);
                }
                self.member_request("moderation.ban", payload, true, cx);
            }
            DialogKind::Info => {}
        }
    }

    pub(super) fn member_request(&mut self, kind: &'static str, payload: Value, close: bool, cx: &mut Context<Self>) {
        self.run_settings(SettingsScope::Member, move |session, generation| async move {
            session.request_on(generation, kind, payload).await
        }, move |app, _, cx| {
            if close {
                app.close_modal(cx);
            }
        }, cx);
    }

    pub(crate) fn member_dialog_dismissible(&self) -> bool {
        !self.members.action.busy() || self.members.dialog.as_ref().is_some_and(|dialog| dialog.kind == DialogKind::Info)
    }

    pub(crate) fn member_action_dialog(&self, cx: &mut Context<Self>) -> (Option<&'static str>, String, Option<String>, AnyElement) {
        let Some(dialog) = &self.members.dialog else { return (None, t("native.members.memberActions").into(), None, div().into_any_element()) };
        let name = &dialog.target.name;
        let (title, description, submit) = match dialog.kind {
            DialogKind::Name => (t("member.nameTitle").into(), t("native.members.useDifferentNameOnThis"), t("member.saveName")),
            DialogKind::Badge => (t_with("member.badgeTitle", &[("name", &name)]), t("native.members.leaveBadgeEmptyToRemove"), t("member.saveBadge")),
            DialogKind::Kick => (t_with("member.kickTitle", &[("name", &name)]), t("native.members.thisDisconnectsThemFromServer"), t("member.kick")),
            DialogKind::Ban => (t_with("member.banTitle", &[("name", &name)]), t("native.members.thisDisconnectsThemAndPrevents"), t("member.ban")),
            DialogKind::Info => (t("member.connectionInfo").into(), "", ""),
        };
        let busy = self.members.action.busy();
        let mut body = div().flex().flex_col().gap(space::LG);
        if let Some(field) = dialog.kind.field() {
            let label = match dialog.kind {
                DialogKind::Name => t("member.displayName"),
                _ => t("member.badge"),
            };
            body = body.child(Field::new(label, self.settings_input(field, "", busy, cx)));
        }
        if dialog.kind == DialogKind::Ban {
            body = body.child(Field::new(t("member.expiresAfter"), Select::new("member-ban-length", BAN_LENGTHS.iter().map(|(label, _)| t(label)))
                .selected(Some(dialog.ban_length)).disabled(busy).on_select(cx.listener(|app, index: &usize, _, cx| {
                    if let Some(dialog) = &mut app.members.dialog {
                        dialog.ban_length = *index;
                        cx.notify();
                    }
                }))));
        }
        if dialog.kind == DialogKind::Info {
            if let Some(details) = &dialog.connection {
                let seconds = details.connected_seconds;
                let elapsed = if seconds >= 3600 { t_with("native.members.hMinS", &[("hours", &(seconds / 3600)), ("minutes", &(seconds / 60 % 60)), ("seconds", &(seconds % 60))]) }
                    else { t_with("native.members.minS", &[("minutes", &(seconds / 60)), ("seconds", &(seconds % 60))]) };
                body = body.children([
                    (t("native.members.serverAddress"), dialog.target.origin.to_string()),
                    (t("native.members.member"), details.display_name.clone()),
                    (t("native.members.channel"), details.channel_name.clone().unwrap_or_else(|| t("native.members.noVoiceChannel").into())),
                    (t("native.members.connectedFor"), elapsed),
                    (t("native.members.latency"), details.latency_ms.map_or_else(|| t("native.members.unavailable").into(), |ms| format!("{ms:.0} ms"))),
                ].map(|(label, value)| div().flex().flex_col().gap(space::XS).text_size(text_small()).child(Hint::new(label)).child(value)));
            } else if self.members.action.error.is_none() {
                body = body.child(Hint::new(t("native.members.loadingConnectionInfo")));
            }
        }
        let info = dialog.kind == DialogKind::Info;
        let destructive = matches!(dialog.kind, DialogKind::Ban | DialogKind::Kick);
        let body = body.children(self.members.action.feedback()).child(DialogActions::new()
            .child(Button::new("member-cancel").label(if info { t("common.done") } else { t("common.cancel") }).disabled(busy && !info)
                .on_click(cx.listener(|app, _, _, cx| app.close_modal(cx))))
            .when(!info, |row| row.child(Button::new("member-submit").primary().label(submit).disabled(busy)
                .when(destructive, Button::destructive).on_click(cx.listener(|app, _, _, cx| app.submit_member_dialog(cx))))));
        (None, title, (!description.is_empty()).then(|| description.into()), body.into_any_element())
    }
}

pub(super) fn roles_menu<'a>(roles: impl IntoIterator<Item = &'a str>) -> Menu {
    let badges = roles.into_iter().map(|role| ui::badge(SharedString::from(role.to_owned()), true)).collect::<Vec<_>>();
    Menu::new().when(!badges.is_empty(), |menu| menu.heading(t("member.roles"))
        .custom(div().flex().flex_wrap().gap(space::XS).children(badges)).separator())
}

fn find_person<'a>(snapshot: &'a Snapshot, account: &'a str, connection: Option<&str>) -> Person<'a> {
    let joined = snapshot.channel_id.as_deref().and_then(|id| snapshot.channel(id));
    let voice = joined.into_iter().chain(snapshot.channels.iter().filter(|channel| Some(channel.id.as_str()) != snapshot.channel_id.as_deref()))
        .find_map(|channel| snapshot.members_in(&channel.id).iter()
            .find(|member| member.account_id == account && connection.is_none_or(|id| member.connection_id == id))
            .map(|member| (channel, member)));
    let presence = snapshot.presence.iter().find(|peer| peer.account_id == account);
    Person { snapshot, account, presence, voice }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn present_chat_author_keeps_hidden_roles_and_is_rank_checked() {
        let snapshot: Snapshot = serde_json::from_value(json!({
            "connectionId": "my-connection",
            "account": { "id": "me", "displayName": "Admin", "role": "administrator" },
            "channelId": null,
            "channels": [],
            "serverPermissions": ["manageRoles", "kick", "ban"],
            "lowerRoles": ["member"],
            "roles": [{ "id": "hidden", "name": "Hidden role", "badgeHidden": true }],
            "presence": [{ "accountId": "peer", "displayName": "Peer", "connections": 1, "roles": ["hidden", "member"] }]
        })).unwrap();
        let person = find_person(&snapshot, "peer", None);
        assert_eq!(person.roles(), ["hidden", "member"]);
        assert_eq!(snapshot.role_name(&person.roles()[0]), Some("Hidden role"));
        assert!(!person.can_badge() && !person.can_kick() && !person.can_ban());
    }
}
