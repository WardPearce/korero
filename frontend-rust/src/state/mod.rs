//! Live application state: saved servers, their sessions, the connect flow, and the conversion
//! from server snapshots to the view models in `data.rs`.
//!
//! The networking itself lives in the `korero-client` crate and runs on [`runtime`]. This module
//! holds what the UI needs to know about it and the GPUI glue (`live.rs`).

pub mod account;
pub mod audio;
pub mod audio_prefs;
pub mod avatars;
pub mod chat;
pub mod direct;
pub mod custom_emoji;
pub mod keys;
pub mod hosted;
pub mod identity;
pub mod live;
pub mod notifications;
pub mod picture;
pub mod prefs;
pub mod runtime;
pub mod server_order;
pub mod shortcuts;
pub mod store;
pub mod voice;

use crate::i18n::t;
use std::collections::{HashMap, HashSet};

use gpui::{SharedString, Task};
use korero_client::hosted::{AccountPreferences, Bookmark, BookmarkPassword, HostedSession};
use korero_client::{CertificateContact, Fingerprint, Identity, Origin, Phase, ServerHttp, ServerInfo, SessionHandle, SessionView, Snapshot, Trust};
use uuid::Uuid;

use crate::data::{Channel, Member};
use store::{IdentityMode, Profile, SavedServer, Store, StoredSession};

/// The device name sent with sign-ins, shown in each server's session list.
pub const DEVICE_NAME: &str = "Korero.chat Native";

/// One saved or connected server.
pub struct LiveServer {
    pub saved: SavedServer,
    /// Persisted in the profile. Servers connected with "Save this server address" unticked live
    /// only for this run.
    pub remembered: bool,
    pub session: Option<SessionHandle>,
    /// Signing in to a saved server from an identity, before a session exists.
    pub connecting: Option<Task<()>>,
    pub view: Option<SessionView>,
    pub info: Option<ServerInfo>,
    /// Why the last attempt to start a session failed, before a session existed.
    pub error: Option<String>,
    /// Polls the session's events; dropping it stops updates.
    pub events: Option<Task<()>>,
    /// Audio for this session's voice channel.
    pub voice: Option<std::sync::Arc<voice::Voice>>,
    pub voice_status: Option<voice::VoiceStatus>,
    pub emojis: custom_emoji::EmojiCatalogState,
}

impl LiveServer {
    pub fn new(saved: SavedServer, remembered: bool) -> Self {
        LiveServer { saved, remembered, session: None, connecting: None, view: None, info: None, error: None, events: None, voice: None, voice_status: None, emojis: Default::default() }
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.view.as_ref().filter(|view| view.phase == Phase::Online).and_then(|view| view.snapshot.as_deref())
    }

    /// True while a session exists and hasn't given up.
    pub fn active(&self) -> bool {
        self.connecting.is_some() || (self.session.is_some() && !matches!(self.view.as_ref().map(|v| v.phase), Some(Phase::Failed | Phase::Closed)))
    }

    /// True when the server has never connected this run, or was disconnected without an
    /// error: nothing worth showing under its name.
    pub fn idle(&self) -> bool {
        self.connecting.is_none() && self.error.is_none() && (self.session.is_none() || self.view.as_ref().is_some_and(|v| v.phase == Phase::Closed))
    }

    pub fn status(&self) -> Option<SharedString> {
        if self.connecting.is_some() {
            return Some(t("native.state.connecting").into());
        }
        if let Some(error) = &self.error {
            return Some(error.clone().into());
        }
        match &self.view {
            _ if self.session.is_none() => Some(t("native.state.selectToConnect").into()),
            None => Some(t("native.state.connecting").into()),
            Some(view) => match view.phase {
                Phase::Online => view.error.clone().map(Into::into),
                Phase::Connecting => Some(t("native.state.connecting").into()),
                Phase::Reconnecting => Some(t("native.state.reconnecting").into()),
                Phase::Failed => Some(view.error.clone().unwrap_or_else(|| t("native.state.disconnected").into()).into()),
                Phase::Closed => Some(t("native.state.selectToConnect").into()),
            },
        }
    }
}

/// Where the connect dialog is.
pub enum ConnectStep {
    Address,
    /// Waiting for the user to approve a certificate. `previous` is set when it changed.
    Trust { contact: CertificateContact, previous: Option<Fingerprint> },
    /// Asking for a setup token, server password, invitation code or display name.
    Access,
}

/// A server whose identity is trusted and whose info has been read, during the connect flow.
#[derive(Clone)]
pub struct Discovery {
    pub http: ServerHttp,
    pub info: ServerInfo,
}

pub struct ConnectFlow {
    pub step: ConnectStep,
    pub busy: bool,
    /// Registration is solving the server's proof-of-work (ALTCHA) challenge.
    pub verifying: bool,
    pub error: Option<String>,
    pub discovery: Option<Discovery>,
    pub invitation_required: bool,
    pub remember: bool,
}

impl ConnectFlow {
    /// The submit button's label while busy, as the web client's `connect.connecting` /
    /// `connect.verifying`.
    pub fn busy_label(&self) -> &'static str {
        if self.verifying { t("native.state.runningSecurityCheck") } else { t("native.state.connecting") }
    }
}

impl Default for ConnectFlow {
    fn default() -> Self {
        ConnectFlow { step: ConnectStep::Address, busy: false, verifying: false, error: None, discovery: None, invitation_required: false, remember: true }
    }
}

pub struct Live {
    pub store: Store,
    pub profile: Profile,
    pub identity: Option<Identity>,
    pub hosted: Option<hosted::HostedProfile>,
    pub servers: Vec<LiveServer>,
    pub connect: ConnectFlow,
    /// The last error from an action like joining a channel, shown until the next action.
    pub notice: Option<String>,
    /// Set while the local identity dialog works.
    pub identity_busy: bool,
    pub identity_error: Option<String>,
    /// File name of the identity backup chosen in the local identity dialog.
    pub backup_name: Option<String>,
    pub account: account::AccountPage,
}

impl Live {
    pub fn load() -> Live {
        let store = Store::open();
        let profile = store.load_profile();
        let mut live = Live {
            store, profile, identity: None, hosted: None, servers: Vec::new(), connect: Default::default(),
            notice: None, identity_busy: false, identity_error: None, backup_name: None, account: Default::default(),
        };
        match live.store.identity_mode() {
            Ok(IdentityMode::Hosted { cache, account }) => match live.store.restore_hosted(cache, account) {
                Ok(session) => live.use_hosted(cache, session),
                Err(error) => live.identity_error = Some(error),
            },
            Ok(IdentityMode::Local) => match live.store.identity() {
                Ok(Some(identity)) => live.use_local(identity),
                Ok(None) => {}
                Err(error) => live.identity_error = Some(error),
            },
            Ok(IdentityMode::SignedOut) => {}
            Err(error) => live.identity_error = Some(error),
        }
        live
    }

    pub fn use_local(&mut self, identity: Identity) {
        self.identity = Some(identity);
        self.hosted = None;
        self.servers = self.profile.servers.iter().cloned().map(|saved| LiveServer::new(saved, true)).collect();
    }

    pub fn use_hosted(&mut self, cache: Uuid, session: HostedSession) {
        self.identity = Some(session.identity);
        self.apply_bookmarks(&session.preferences.servers);
        self.hosted = Some(hosted::HostedProfile::new(cache, session.account, session.preferences));
    }

    pub fn username(&self) -> &str {
        if let Some(hosted) = &self.hosted { hosted.account.username() } else { &self.profile.username }
    }

    /// Whether the stored identity has the username a new server account starts with. A profile
    /// can lose it while the key stays in the credential store, and servers reject an empty name.
    pub fn identity_ready(&self) -> bool {
        self.identity.is_some() && valid_username(self.username())
    }

    pub fn index_of(&self, origin: &korero_client::Origin) -> Option<usize> {
        self.servers.iter().position(|server| &server.saved.origin == origin)
    }

    /// Writes the remembered servers to the profile.
    pub fn save_profile(&mut self) -> Result<(), String> {
        if self.hosted.is_none() && self.identity.is_some() {
            self.profile.servers = self.servers.iter().filter(|s| s.remembered).map(|s| s.saved.clone()).collect();
        }
        self.store.save_profile(&self.profile)
    }

    pub fn local_preferences(&self) -> AccountPreferences {
        AccountPreferences {
            servers: self.profile.servers.iter().map(SavedServer::bookmark).collect(),
            server_passwords: Some(self.profile.servers.iter()
                .filter_map(|server| self.store.bookmark_password(&server.origin))
                .filter(BookmarkPassword::is_valid)
                .collect()),
            appearance: None,
        }
    }

    pub fn saved_server(&self, bookmark: Bookmark) -> SavedServer {
        let known = self.profile.known_servers.get(&bookmark.origin);
        let local = self.profile.servers.iter().find(|server| server.origin == bookmark.origin);
        SavedServer {
            origin: bookmark.origin, name: bookmark.name, password_required: bookmark.password_required,
            auto_connect: bookmark.auto_connect,
            server_id: known.map(|server| server.server_id.clone()).or_else(|| local.map(|s| s.server_id.clone())).unwrap_or_default(),
            trust: known.map(|server| server.trust).or_else(|| local.map(|s| s.trust)).unwrap_or(Trust::Public),
        }
    }

    pub fn bookmark_password(&self, origin: &Origin, server_id: &str) -> Option<String> {
        self.bookmark_passwords(origin).into_iter().find(|entry| entry.server_id == server_id).map(|entry| entry.password)
    }

    pub fn bookmark_passwords(&self, origin: &Origin) -> Vec<BookmarkPassword> {
        if let Some(hosted) = &self.hosted {
            return hosted.passwords(origin);
        }
        self.store.bookmark_password(origin).into_iter().collect()
    }

    pub fn stored_session(&self, server: &SavedServer) -> Option<StoredSession> {
        let key = self.identity.as_ref()?.public_key();
        self.store.session(&server.origin, &key).filter(|session| session.server_id == server.server_id)
    }

    pub fn save_server_session(&self, origin: &Origin, session: &StoredSession) -> Result<(), String> {
        if let Some(identity) = &self.identity {
            self.store.save_session(origin, &identity.public_key(), session)?;
        }
        Ok(())
    }

    pub fn forget_server_session(&self, origin: &Origin) {
        if let Some(identity) = &self.identity {
            self.store.forget_session(origin, &identity.public_key());
        }
    }

    pub fn apply_bookmarks(&mut self, bookmarks: &[Bookmark]) {
        let by_origin: HashMap<_, _> = bookmarks.iter().map(|bookmark| (&bookmark.origin, bookmark)).collect();
        self.servers.retain_mut(|server| {
            if let Some(bookmark) = by_origin.get(&server.saved.origin) {
                server.saved.name = bookmark.name.clone();
                server.saved.password_required = bookmark.password_required;
                server.saved.auto_connect = bookmark.auto_connect;
                server.remembered = true;
            } else if server.remembered {
                server.remembered = false;
                return server.active();
            }
            true
        });
        let existing: HashSet<_> = self.servers.iter().map(|server| &server.saved.origin).collect();
        let missing: Vec<_> = bookmarks.iter().filter(|bookmark| !existing.contains(&bookmark.origin))
            .map(|bookmark| LiveServer::new(self.saved_server(bookmark.clone()), true)).collect();
        self.servers.extend(missing);
    }
}

/// The server's display name rule for new accounts: 4 to 32 characters.
pub fn valid_username(name: &str) -> bool {
    (4..=32).contains(&name.chars().count())
        && !name.trim().is_empty()
        && !name.chars().any(|ch| matches!(ch,
            '\u{0000}'..='\u{001f}' | '\u{007f}' | '\u{00ad}' | '\u{061c}' | '\u{180e}'
            | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}'
        ))
}

/// Built-in role IDs, fixed across servers (`frontend/src/lib/roles.ts`).
const GUEST_ROLE: &str = "00000000-0000-4000-8000-000000000100";
const MEMBER_ROLE: &str = "00000000-0000-4000-8000-000000000101";

/// The role shown next to a member's name: their highest held role that is neither a base role
/// nor marked "Do not display".
fn displayed_role(snapshot: &Snapshot, member: &korero_client::Member) -> Option<SharedString> {
    member.held_roles().iter()
        .filter(|id| id.as_str() != GUEST_ROLE && id.as_str() != MEMBER_ROLE)
        .find(|id| !snapshot.roles.iter().any(|role| &role.id == *id && role.badge_hidden))
        .map(|id| snapshot.role_name(id).unwrap_or(t("native.state.unknownRole")).to_owned().into())
}

fn member_view(snapshot: &Snapshot, member: &korero_client::Member) -> Member {
    let sharing_screen = snapshot.screens.as_ref().is_some_and(|screens| screens.iter().any(|s| s.connection_id == member.connection_id));
    Member {
        name: member.display_name.clone().into(),
        role: displayed_role(snapshot, member),
        badge: member.badge.clone().filter(|b| !b.is_empty()).map(Into::into),
        speaking: member.speaking,
        // Server mute and deafen show the same way as the member's own.
        muted: member.muted || member.admin_muted,
        deafened: member.deafened || member.admin_deafened,
        afk: member.afk.then(|| member.afk_message.clone().unwrap_or_default().into()),
        sharing_screen,
        talk_request: member.talk_request.is_some(),
        connection_id: Some(member.connection_id.clone()),
        account_id: Some(member.account_id.clone()),
    }
}

/// Turns the snapshot's flat channel list into the tree the channel pane draws, in depth-first
/// order with siblings sorted by position. Channels whose parent isn't visible become roots.
pub fn channels_from_snapshot(snapshot: &Snapshot) -> Vec<Channel> {
    let mut children: HashMap<Option<&str>, Vec<&korero_client::Channel>> = HashMap::new();
    let ids: std::collections::HashSet<&str> = snapshot.channels.iter().map(|c| c.id.as_str()).collect();
    for channel in &snapshot.channels {
        let parent = channel.parent_id.as_deref().filter(|p| ids.contains(p));
        children.entry(parent).or_default().push(channel);
    }
    for list in children.values_mut() {
        list.sort_by(|a, b| a.position.unwrap_or(i64::MAX).cmp(&b.position.unwrap_or(i64::MAX)).then_with(|| a.name.cmp(&b.name)));
    }
    let mut out = Vec::new();
    fn visit(snapshot: &Snapshot, children: &HashMap<Option<&str>, Vec<&korero_client::Channel>>, parent: Option<&str>, parent_index: Option<usize>, out: &mut Vec<Channel>) {
        for channel in children.get(&parent).into_iter().flatten() {
            let members: Vec<Member> = if snapshot.channel_id.as_deref() == Some(channel.id.as_str()) {
                // `members` has no speaking flag, only the tree's copy of the channel does, so
                // whoever was already speaking when we joined or refreshed would show silent.
                let tree = snapshot.channel_members.as_ref().and_then(|all| all.get(&channel.id));
                snapshot
                    .members
                    .iter()
                    .map(|m| {
                        let mut view = member_view(snapshot, m);
                        view.speaking |= tree.is_some_and(|tree| tree.iter().any(|t| t.connection_id == m.connection_id && t.speaking));
                        view
                    })
                    .collect()
            } else {
                snapshot
                    .channel_members
                    .as_ref()
                    .and_then(|all| all.get(&channel.id))
                    .map(|list| list.iter().map(|m| member_view(snapshot, m)).collect())
                    .unwrap_or_default()
            };
            let index = out.len();
            out.push(Channel {
                id: index,
                parent: parent_index,
                name: channel.name.clone().into(),
                icon: channel.icon.clone().filter(|i| !i.is_empty()).map(Into::into),
                description: channel.description.clone().into(),
                password: channel.needs_password(),
                members,
                remote_id: Some(channel.id.clone()),
            });
            visit(snapshot, children, Some(channel.id.as_str()), Some(index), out);
        }
    }
    visit(snapshot, &children, None, None, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snapshot() -> Snapshot {
        serde_json::from_value(json!({
            "connectionId": "c1",
            "account": { "id": "a1", "displayName": "Ward", "role": "00000000-0000-4000-8000-000000000104" },
            "channelId": "lobby",
            "channels": [
                { "id": "games", "name": "Games", "parentId": "lobby", "position": 1 },
                { "id": "music", "name": "Music", "parentId": null, "position": 2, "passwordRequired": true },
                { "id": "lobby", "name": "Lobby", "parentId": null, "position": 0 },
                { "id": "orphan", "name": "Orphan", "parentId": "hidden", "position": 3 },
                { "id": "quiet", "name": "Quiet", "parentId": "lobby", "position": 0, "passwordRequired": true, "passwordUsed": true }
            ],
            "members": [
                { "connectionId": "c1", "accountId": "a1", "displayName": "Ward", "muted": true, "deafened": false, "adminMuted": false,
                  "roles": ["00000000-0000-4000-8000-000000000104", "00000000-0000-4000-8000-000000000101"] },
                { "connectionId": "c2", "accountId": "a2", "displayName": "Mere", "muted": false, "deafened": false, "adminMuted": false,
                  "adminDeafened": true, "afk": true, "afkMessage": "dinner", "roles": ["00000000-0000-4000-8000-000000000101"], "badge": "Bot" }
            ],
            "channelMembers": { "games": [ { "connectionId": "c3", "accountId": "a3", "displayName": "Sam", "muted": false, "deafened": false, "adminMuted": false, "roles": ["hidden-role"] } ] },
            "roles": [
                { "id": "00000000-0000-4000-8000-000000000104", "name": "Owner", "builtIn": true },
                { "id": "hidden-role", "name": "Secret", "badgeHidden": true }
            ],
            "presence": [], "serverPermissions": []
        }))
        .unwrap()
    }

    #[test]
    fn builds_a_sorted_tree_with_members() {
        let channels = channels_from_snapshot(&snapshot());
        let names: Vec<&str> = channels.iter().map(|c| c.name.as_ref()).collect();
        assert_eq!(names, ["Lobby", "Quiet", "Games", "Music", "Orphan"]);
        assert_eq!(channels[1].parent, Some(0));
        assert_eq!(channels[2].parent, Some(0));
        assert_eq!(channels[4].parent, None, "a channel under an invisible parent becomes a root");
        assert!(channels[3].password && !channels[1].password, "a used password needs no prompt");
        assert_eq!(channels[0].members.len(), 2);
        assert_eq!(channels[2].members[0].name.as_ref(), "Sam");
    }

    #[test]
    fn member_rows_follow_the_web_client() {
        let channels = channels_from_snapshot(&snapshot());
        let ward = &channels[0].members[0];
        assert_eq!(ward.role.as_ref().map(|r| r.as_ref()), Some("Owner"));
        assert!(ward.muted);
        let mere = &channels[0].members[1];
        assert_eq!(mere.role, None, "base roles are not shown");
        assert!(mere.deafened, "server deafen shows as deafened");
        assert_eq!(mere.afk.as_ref().map(|a| a.as_ref()), Some("dinner"));
        assert_eq!(mere.badge.as_ref().map(|b| b.as_ref()), Some("Bot"));
        assert_eq!(channels[2].members[0].role, None, "hidden roles are not shown");
    }

    #[test]
    fn shows_who_is_already_speaking_in_the_joined_channel() {
        // The server's `members` list has no speaking flag; the channel tree's copy does.
        let mut snapshot = snapshot();
        let mut tree = snapshot.members.clone();
        tree[1].speaking = true;
        snapshot.channel_members.get_or_insert_with(Default::default).insert("lobby".into(), tree);
        let channels = channels_from_snapshot(&snapshot);
        assert!(!channels[0].members[0].speaking);
        assert!(channels[0].members[1].speaking, "Mere was speaking when we joined");
    }
}
