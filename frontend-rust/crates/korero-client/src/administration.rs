//! Wire types for the settings routes in `sdk/src/http.ts`.

use std::collections::BTreeMap;

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Result, SessionHandle};

/// Mirrors the server's URL shape checks. The server decides which hosts are allowed.
pub fn valid_image_url(value: &str) -> bool {
    url::Url::parse(value).is_ok_and(|url| {
        url.scheme() == "https" && url.username().is_empty() && url.password().is_none() && url.as_str().len() <= 512
    })
}

pub fn query_path(path: &str, parameters: &[(&str, Option<&str>)]) -> String {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(parameters.iter().filter_map(|(key, value)| Some((*key, (*value)?))))
        .finish();
    if query.is_empty() {
        return path.to_owned();
    }
    format!("{path}?{query}")
}

pub fn channel_permissions_path(id: &str) -> String {
    format!("/api/v1/channels/{}/permissions", path_segment(id))
}

pub fn invitation_path(id: &str) -> String {
    format!("/api/v1/admin/invitations/{}", path_segment(id))
}

fn path_segment(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

impl SessionHandle {
    pub async fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        let token = self.tokens().access_token().await?;
        self.http().get(path, Some(&token)).await
    }

    pub async fn post_json<T: serde::de::DeserializeOwned>(&self, path: &str, body: &Value) -> Result<T> {
        let token = self.tokens().access_token().await?;
        self.http().post(path, body, Some(&token)).await
    }

    pub async fn patch_json<T: serde::de::DeserializeOwned>(&self, path: &str, body: &Value) -> Result<T> {
        let token = self.tokens().access_token().await?;
        self.http().patch(path, body, Some(&token)).await
    }

    pub async fn delete_json<T: serde::de::DeserializeOwned>(&self, path: &str, body: Option<&Value>) -> Result<T> {
        let token = self.tokens().access_token().await?;
        self.http().delete(path, body, Some(&token)).await
    }

    pub async fn upload_custom_emoji(&self, kind: EmojiKind, name: &str, bytes: &[u8]) -> Result<CustomEmoji> {
        let body = serde_json::json!({ "kind": kind, "name": name, "data": STANDARD.encode(bytes) });
        self.post_json("/api/v1/emojis", &body).await
    }

    pub async fn custom_emoji_image(&self, id: &str, max_bytes: u64) -> Result<Vec<u8>> {
        #[derive(Deserialize)]
        struct Image {
            data: String,
        }

        let token = self.tokens().access_token().await?;
        let path = format!("/api/v1/emojis/{}", path_segment(id));
        let max_bytes = max_bytes.min(4 * 1024 * 1024);
        let image: Image = self.http().get_bounded(&path, &token, max_bytes.div_ceil(3) * 4 + 1_024).await?;
        let bytes = STANDARD.decode(image.data).map_err(|_| crate::Error::Protocol("The server sent an unreadable emoji image.".into()))?;
        if bytes.len() as u64 > max_bytes {
            return Err(crate::Error::Protocol("The emoji image exceeded its declared size.".into()));
        }
        Ok(bytes)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelSaved {
    pub channel_id: String,
    pub state: crate::Snapshot,
}

#[derive(Clone, Deserialize)]
pub struct ChannelPermissions {
    pub editable: Vec<String>,
    pub roles: Vec<ChannelRole>,
}

#[derive(Clone, Deserialize)]
pub struct ChannelRole {
    pub id: String,
    pub name: String,
    pub permissions: BTreeMap<String, ChannelGrant>,
}

#[derive(Clone, Copy, Deserialize)]
pub struct ChannelGrant {
    pub allow: Option<bool>,
    pub inherited: bool,
}

#[derive(Serialize)]
pub struct ChannelOverride {
    pub role: String,
    pub permission: String,
    pub allow: Option<bool>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerPreferences {
    pub motd: String,
    pub motd_html: Option<String>,
    pub default_role: String,
    #[serde(default)]
    pub can_set_default_role: bool,
    #[serde(default)]
    pub default_roles: Vec<String>,
    pub default_audio_bitrate: Option<u32>,
    pub configured_audio_bitrate: Option<u32>,
    #[serde(default)]
    pub audio_bitrate_locked: bool,
    pub max_attachment_mi_b: Option<u64>,
    pub max_supported_attachment_mi_b: Option<u64>,
    pub afk_timeout_minutes: Option<u64>,
    pub max_afk_timeout_minutes: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerBanner {
    pub banner_image_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountPage {
    pub accounts: Vec<AdminAccount>,
    pub next: Option<String>,
    pub roles: Vec<String>,
    #[serde(default)]
    pub all_roles: Vec<String>,
    #[serde(default)]
    pub built_in_roles: Vec<RoleDefinition>,
    #[serde(default)]
    pub custom_roles: Vec<RoleDefinition>,
    #[serde(default)]
    pub assignable_permissions: Vec<String>,
    #[serde(default)]
    pub can_define_roles: bool,
    pub default_role: Option<String>,
    #[serde(default)]
    pub registration_permissions: Vec<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminAccount {
    pub id: String,
    pub display_name: String,
    pub roles: Option<Vec<String>>,
    pub role: Option<String>,
    pub badge: Option<String>,
    pub editable: bool,
    pub badge_editable: Option<bool>,
    #[serde(default)]
    pub bannable: bool,
    #[serde(default)]
    pub banned: bool,
    pub banned_until: Option<i64>,
}

impl AdminAccount {
    pub fn held_roles(&self) -> &[String] {
        self.roles.as_deref().unwrap_or_else(|| self.role.as_slice())
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleDefinition {
    pub id: String,
    pub name: String,
    pub permissions: Vec<String>,
    #[serde(default)]
    pub mentionable: bool,
    #[serde(default)]
    pub badge_hidden: bool,
    pub talk_power: Option<u32>,
    #[serde(default)]
    pub editable: bool,
    #[serde(default)]
    pub renamable: bool,
    pub default_permissions: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub struct AccountRoles {
    pub roles: Vec<String>,
}

#[derive(Deserialize)]
pub struct AccountBadge {
    pub badge: Option<String>,
}

#[derive(Deserialize)]
pub struct Invitations {
    pub invitations: Vec<Invitation>,
}

#[derive(Deserialize)]
pub struct CreatedInvitation {
    pub id: String,
    pub token: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Invitation {
    pub id: String,
    pub created_by: Option<String>,
    pub expires_at: Option<i64>,
    pub uses_left: Option<u32>,
    #[serde(default)]
    pub uses: u64,
}

#[derive(Deserialize)]
pub struct InvitationAnalytics {
    pub inviters: Vec<Inviter>,
    pub redemptions: Vec<Redemption>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Inviter {
    pub account_id: String,
    pub display_name: String,
    pub invitations: u64,
    pub uses: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Redemption {
    pub redeemed_at: i64,
    pub display_name: String,
    pub invited_by_name: String,
}

#[derive(Deserialize)]
pub struct AuditPage {
    pub events: Vec<AuditEvent>,
    pub next: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEvent {
    pub action: String,
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    pub target_id: Option<String>,
    pub target_name: Option<String>,
    pub created_at: i64,
    pub details: Option<BTreeMap<String, Value>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerMetrics {
    pub sampled_at: i64,
    pub connections: Connections,
    pub bandwidth: Bandwidth,
    pub storage: ServerStorage,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connections {
    pub users: u64,
    pub connections: u64,
    pub voice_channels: u64,
    pub max_users: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bandwidth {
    pub inbound_bitrate: f64,
    pub outbound_bitrate: f64,
    pub transports: u64,
    pub egress_limit: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStorage {
    pub messages: StorageBudget,
    pub attachments: AttachmentStorage,
    pub hosted_accounts: HostedAccountStorage,
    pub custom_emojis: Option<EmojiStorage>,
    pub database: DatabaseStorage,
}

#[derive(Deserialize)]
pub struct StorageBudget {
    pub used: u64,
    pub limit: u64,
}

#[derive(Deserialize)]
pub struct AttachmentStorage {
    #[serde(flatten)]
    pub budget: StorageBudget,
    pub enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostedAccountStorage {
    #[serde(flatten)]
    pub budget: StorageBudget,
    pub accounts: u64,
    pub account_limit: u64,
    pub registration: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmojiStorage {
    #[serde(flatten)]
    pub budget: StorageBudget,
    pub count: u64,
    pub count_limit: u64,
}

#[derive(Deserialize)]
pub struct DatabaseStorage {
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum EmojiKind {
    #[default]
    Emoji,
    Sticker,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CustomEmoji {
    pub id: String,
    pub kind: EmojiKind,
    pub name: String,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub animated: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmojiCatalog {
    pub custom_emojis: Vec<CustomEmoji>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmojiLimits {
    pub emoji_bytes: u64,
    pub sticker_bytes: u64,
    pub emoji_side: u32,
    pub sticker_side: u32,
    pub storage_bytes: u64,
    pub count: u64,
}
