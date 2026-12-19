//! Wire types for protocol v2 (`docs/protocol.md`, `sdk/src/types.ts`).
//!
//! Fields the native client does not use yet are left out; serde ignores them. Optional fields
//! that newer servers add are `Option` or `#[serde(default)]` so older servers still parse.
//! Media payloads stay as `serde_json::Value` so unknown fields pass through untouched.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The protocol version this client speaks. The WebSocket envelope itself stays at version 1.
pub const PROTOCOL_VERSION: u32 = 2;
pub const ENVELOPE_VERSION: u32 = 1;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub server_id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub protocol_versions: Vec<u32>,
    pub registration: Registration,
    #[serde(default)]
    pub setup_required: bool,
    #[serde(default)]
    pub owner_recovery: bool,
    #[serde(default)]
    pub password_required: bool,
    #[serde(default)]
    pub invitation_password_bypass: bool,
    #[serde(default)]
    pub talk_power: bool,
    #[serde(default)]
    pub channel_backgrounds: bool,
    #[serde(default)]
    pub channel_icons: bool,
    #[serde(default)]
    pub channel_audio_quality: bool,
    #[serde(default)]
    pub server_administration: bool,
    #[serde(default)]
    pub extended_server_administration: bool,
    /// An explicit null means this server supports banners but has none set.
    #[serde(default, deserialize_with = "present")]
    pub banner_image_url: Option<Option<String>>,
    #[serde(default)]
    pub custom_emoji_limits: Option<crate::administration::EmojiLimits>,
    #[serde(default)]
    pub max_web_socket_bytes: Option<u64>,
    /// Optional metadata; it cannot establish trust on its own.
    #[serde(default)]
    pub fingerprint: Option<String>,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

impl ServerInfo {
    pub fn supports_current_protocol(&self) -> bool {
        self.protocol_versions.contains(&PROTOCOL_VERSION)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Registration {
    Open,
    Invitation,
    Admin,
    Disabled,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub protocol_versions: Vec<u32>,
    pub websocket_path: String,
    pub audio: String,
    pub target_audio_bitrate: u32,
    pub heartbeat_seconds: f64,
    pub max_web_socket_bytes: u64,
    pub udp: bool,
    pub tcp: bool,
    pub text_persistence: bool,
    /// Only sent to signed-in callers.
    #[serde(default)]
    pub ice_servers: Option<Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub display_name: String,
    /// ID of the highest-ranked held role. Resolve its name through [`Snapshot::roles`].
    pub role: String,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub avatar_id: Option<String>,
}

/// Device credentials returned by sign-in, registration, bootstrap and refresh. `Debug` hides tokens.
#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Credentials {
    pub session_id: String,
    pub access_token: String,
    pub refresh_token: String,
    pub access_expires_at: i64,
    pub refresh_expires_at: i64,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("session_id", &self.session_id)
            .field("access_expires_at", &self.access_expires_at)
            .field("refresh_expires_at", &self.refresh_expires_at)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedIn {
    #[serde(flatten)]
    pub credentials: Credentials,
    pub account: Account,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityChallenge {
    pub id: String,
    pub origin: String,
    pub server_id: String,
    pub operation: String,
    pub public_key: String,
    pub device_name: String,
    pub binding: String,
    pub expires_at: i64,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTicket {
    pub ticket: String,
    pub expires_at: i64,
}

impl std::fmt::Debug for ConnectionTicket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectionTicket").field("expires_at", &self.expires_at).finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSession {
    pub id: String,
    pub device_name: String,
    pub created_at: i64,
    pub last_active: i64,
    pub expires_at: i64,
    #[serde(default)]
    pub current: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoleSummary {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub mentionable: bool,
    #[serde(default)]
    pub badge_hidden: bool,
    #[serde(default)]
    pub built_in: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub parent_id: Option<String>,
    #[serde(default)]
    pub position: Option<i64>,
    #[serde(default)]
    pub capacity: Option<u32>,
    #[serde(default)]
    pub temporary: bool,
    #[serde(default)]
    pub password_required: bool,
    #[serde(default)]
    pub password_used: Option<bool>,
    #[serde(default)]
    pub can_bypass_password: Option<bool>,
    #[serde(default)]
    pub background_image_url: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub can_edit: Option<bool>,
    #[serde(default)]
    pub can_delete: Option<bool>,
    #[serde(default)]
    pub can_set_password: Option<bool>,
    #[serde(default)]
    pub can_reparent: Option<bool>,
    #[serde(default)]
    pub can_set_audio_bitrate: Option<bool>,
    #[serde(default)]
    pub can_manage_permissions: Option<bool>,
    #[serde(default)]
    pub can_chat: Option<bool>,
    #[serde(default)]
    pub can_attach_files: Option<bool>,
    #[serde(default)]
    pub can_delete_messages: bool,
    #[serde(default)]
    pub can_pin_messages: bool,
    #[serde(default)]
    pub message_pins: bool,
    #[serde(default)]
    pub message_reactions: bool,
    #[serde(default)]
    pub message_search: bool,
    #[serde(default)]
    pub can_mute: Option<bool>,
    #[serde(default)]
    pub can_move: Option<bool>,
    #[serde(default)]
    pub audio_bitrate: Option<u32>,
    #[serde(default)]
    pub needed_talk_power: Option<u32>,
    #[serde(default)]
    pub can_grant_talk: Option<bool>,
}

impl Channel {
    /// Whether joining needs a password prompt for this account.
    pub fn needs_password(&self) -> bool {
        self.password_required && self.password_used != Some(true) && self.can_bypass_password != Some(true)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TalkRequest {
    pub message: String,
    pub requested_at: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TalkGrant {
    pub expires_at: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub connection_id: String,
    pub account_id: String,
    pub display_name: String,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub deafened: bool,
    #[serde(default)]
    pub afk: bool,
    #[serde(default)]
    pub afk_message: Option<String>,
    #[serde(default)]
    pub admin_muted: bool,
    #[serde(default)]
    pub admin_deafened: bool,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub speaking: bool,
    /// Whether the member passes the channel's talk power check. Absent on older servers.
    #[serde(default)]
    pub can_talk: Option<bool>,
    #[serde(default)]
    pub talk_granted: Option<TalkGrant>,
    #[serde(default)]
    pub talk_request: Option<TalkRequest>,
}

impl Member {
    pub fn held_roles(&self) -> &[String] {
        if self.roles.is_empty() { self.role.as_slice() } else { &self.roles }
    }

    /// Mirrors `canReceive` in `web-voice.ts`.
    pub fn can_receive(&self) -> bool {
        !self.deafened && !self.admin_deafened && !self.afk
    }

    /// Mirrors `canSend` in `web-voice.ts`. The server remains authoritative and also enforces it.
    pub fn can_send(&self) -> bool {
        self.can_receive() && !self.muted && !self.admin_muted && self.can_talk != Some(false)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Presence {
    pub account_id: String,
    pub display_name: String,
    pub connections: u32,
    #[serde(default)]
    pub avatar_id: Option<String>,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub badge: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DirectPermissions {
    #[serde(default)]
    pub can_send: Option<bool>,
    #[serde(default)]
    pub blocked_accounts: Vec<String>,
    #[serde(default)]
    pub max_bytes: usize,
    #[serde(default)]
    pub persistent: bool,
    #[serde(default)]
    pub offline_delivery: bool,
    #[serde(default)]
    pub contact_proof: bool,
    #[serde(default)]
    pub can_attach_files: bool,
}

impl DirectPermissions {
    pub fn accepts_offline(&self) -> bool {
        self.persistent || self.offline_delivery
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScreenShare {
    pub producer_id: String,
    pub connection_id: String,
    #[serde(default)]
    pub audio_producer_id: Option<String>,
    #[serde(default)]
    pub screen_number: Option<u32>,
    #[serde(default)]
    pub viewer_count: u32,
    #[serde(default)]
    pub viewer_account_ids: Vec<String>,
}

/// The authoritative state returned by `connection.authenticate`, `state.get`, `channel.join`
/// and `channel.leave`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub connection_id: String,
    pub account: Account,
    pub channel_id: Option<String>,
    #[serde(default)]
    pub total_users: Option<u32>,
    pub channels: Vec<Channel>,
    #[serde(default)]
    pub presence: Vec<Presence>,
    /// Members of the joined channel.
    #[serde(default)]
    pub members: Vec<Member>,
    /// Members of every visible channel, keyed by channel ID, on servers that send it.
    #[serde(default)]
    pub channel_members: Option<std::collections::BTreeMap<String, Vec<Member>>>,
    #[serde(default)]
    pub server_permissions: Vec<String>,
    #[serde(default)]
    pub lower_roles: Vec<String>,
    #[serde(default)]
    pub assignable_roles: Vec<String>,
    #[serde(default)]
    pub roles: Vec<RoleSummary>,
    #[serde(default)]
    pub banner_image_url: Option<String>,
    #[serde(default)]
    pub motd: Option<String>,
    #[serde(default)]
    pub can_send_text: Option<bool>,
    #[serde(default)]
    pub can_attach_files: bool,
    #[serde(default)]
    pub max_attachment_bytes: Option<u64>,
    #[serde(default)]
    pub message_history_cursor: bool,
    #[serde(default)]
    pub target_audio_bitrate: Option<u32>,
    #[serde(default)]
    pub can_reorder_channels: Option<bool>,
    #[serde(default)]
    pub direct_messages: Option<DirectPermissions>,
    #[serde(default)]
    pub poke_max_length: Option<usize>,
    #[serde(default)]
    pub accounts_revision: Option<u64>,
    #[serde(default)]
    pub screens: Option<Vec<ScreenShare>>,
    /// Cameras shared in the current channel. Older servers leave it out.
    #[serde(default)]
    pub cameras: Option<Vec<ScreenShare>>,
    /// Whether this connection may publish its camera here (`speak` and `useCamera`). Older
    /// servers leave it out; they follow `can_share_screen`.
    #[serde(default)]
    pub can_use_camera: Option<bool>,
    /// Whether this connection may publish a screen share in its current channel (`speak` and
    /// `shareScreen` there).
    #[serde(default)]
    pub can_share_screen: bool,
    /// Roles anyone here may mention; older servers leave it out and mark roles instead.
    #[serde(default)]
    pub mentionable_roles: Option<Vec<String>>,
    /// The server has a custom emoji catalog, listed separately when `custom_emojis` is missing.
    #[serde(default)]
    pub custom_emoji_catalog: bool,
    #[serde(default)]
    pub custom_emojis: Option<Vec<crate::administration::CustomEmoji>>,
}

impl Snapshot {
    pub fn can_send_direct(&self) -> bool {
        self.direct_messages.as_ref().is_some_and(|direct| {
            direct.can_send.unwrap_or_else(|| self.has_permission("text"))
        })
    }

    pub fn me(&self) -> Option<&Member> {
        self.members.iter().find(|m| m.connection_id == self.connection_id)
    }

    pub fn channel(&self, id: &str) -> Option<&Channel> {
        self.channels.iter().find(|c| c.id == id)
    }

    pub fn members_in(&self, id: &str) -> &[Member] {
        if self.channel_id.as_deref() == Some(id) {
            &self.members
        } else {
            self.channel_members.as_ref().and_then(|roster| roster.get(id)).map_or(&[], Vec::as_slice)
        }
    }

    pub fn role_name(&self, id: &str) -> Option<&str> {
        self.roles.iter().find(|r| r.id == id).map(|r| r.name.as_str())
    }

    pub fn has_permission(&self, permission: &str) -> bool {
        self.server_permissions.iter().any(|p| p == permission)
    }

    /// Opus target bitrate for the joined channel: its override, else the server default.
    pub fn audio_bitrate(&self) -> u32 {
        self.channel_id
            .as_deref()
            .and_then(|id| self.channel(id))
            .and_then(|c| c.audio_bitrate)
            .or(self.target_audio_bitrate)
            .unwrap_or(48_000)
    }
}

/// `presence.set`. Omitted fields keep their value, so every field is optional.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PresenceUpdate {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deafened: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub afk: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub afk_message: Option<String>,
}

impl PresenceUpdate {
    pub fn is_empty(&self) -> bool {
        self == &PresenceUpdate::default()
    }

    /// Later values win, so the reconnect state is the accumulation of every update.
    pub fn merge(&mut self, other: &PresenceUpdate) {
        if other.muted.is_some() {
            self.muted = other.muted;
        }
        if other.deafened.is_some() {
            self.deafened = other.deafened;
        }
        if other.afk.is_some() {
            self.afk = other.afk;
        }
        if other.afk_message.is_some() {
            self.afk_message = other.afk_message.clone();
        }
    }
}

/// A server-pushed event: an envelope whose `type` is not `response`.
#[derive(Clone, Debug)]
pub struct Event {
    pub kind: String,
    pub payload: Value,
}

/// Events after which the TypeScript SDK refetches the snapshot with `state.get` rather than
/// patching it. The native client does the same, so its view never drifts from the server's.
pub const SNAPSHOT_EVENTS: &[&str] = &[
    "channel.viewEnded",
    "state.invalidated",
    "presence.changed",
    "presence.offline",
    "channel.member",
    "channel.userJoined",
    "channel.userLeft",
    "channel.userChanged",
    "channel.changed",
    "server.changed",
    "media.screenAvailable",
    "media.screenClosed",
    "media.screenViewersChanged",
    "media.cameraAvailable",
    "media.cameraClosed",
    "media.reset",
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn presence_update_omits_unset_fields() {
        let update = PresenceUpdate { muted: Some(true), ..Default::default() };
        assert_eq!(serde_json::to_value(&update).unwrap(), json!({ "muted": true }));
        let mut total = PresenceUpdate { deafened: Some(true), ..Default::default() };
        total.merge(&update);
        assert_eq!(serde_json::to_value(&total).unwrap(), json!({ "muted": true, "deafened": true }));
    }

    #[test]
    fn member_voice_permissions_match_web_voice() {
        let mut member: Member = serde_json::from_value(json!({
            "connectionId": "c", "accountId": "a", "displayName": "A", "muted": false, "deafened": false, "adminMuted": false
        }))
        .unwrap();
        assert!(member.can_send() && member.can_receive());
        member.can_talk = Some(false);
        assert!(!member.can_send() && member.can_receive());
        member.can_talk = None;
        member.afk = true;
        assert!(!member.can_send() && !member.can_receive());
        member.afk = false;
        member.admin_deafened = true;
        assert!(!member.can_receive());
    }

    #[test]
    fn channel_password_prompt() {
        let mut channel: Channel = serde_json::from_value(json!({ "id": "x", "name": "X", "parentId": null, "passwordRequired": true })).unwrap();
        assert!(channel.needs_password());
        channel.password_used = Some(true);
        assert!(!channel.needs_password());
    }
}
