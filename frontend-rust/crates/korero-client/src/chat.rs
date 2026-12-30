//! Channel chat over the same WebSocket and trusted HTTP connection as the workspace.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{Error, Result, SessionHandle};

pub const MAX_FILES: usize = 10;
pub const MAX_TEXT: usize = 8192;
pub const DEFAULT_FILE_LIMIT: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub channel_id: String,
    pub sender_id: String,
    pub sender_name: Option<String>,
    pub created_at: i64,
    pub edited_at: Option<i64>,
    pub text: String,
    /// Sanitized chat markup (`p`, `strong`, `ul` …) when the message has formatting.
    #[serde(default)]
    pub html: Option<String>,
    pub reply_to: Option<Reply>,
    pub pinned_at: Option<i64>,
    pub sticker_id: Option<String>,
    #[serde(default)]
    pub mentions: Mentions,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

impl Message {
    pub fn cursor(&self) -> HistoryCursor {
        HistoryCursor { created_at: self.created_at, id: self.id.clone() }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub id: String,
    pub sender_name: Option<String>,
    pub text: Option<String>,
    pub attachment_name: Option<String>,
    #[serde(default)]
    pub missing: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Mentions {
    #[serde(default)]
    pub accounts: Vec<String>,
    #[serde(default)]
    pub roles: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    pub count: u32,
    pub me: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub size: u64,
}

pub struct UploadFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryCursor {
    pub created_at: i64,
    pub id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinCursor {
    pub pinned_at: i64,
    pub id: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub id: String,
    pub sender_name: Option<String>,
    pub sender_id: String,
    pub created_at: i64,
    pub text: String,
    pub attachment_name: Option<String>,
    pub sticker_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PreviewPage<C> {
    pub messages: Vec<Preview>,
    pub next: Option<C>,
}

/// A channel and the connection that authorized its chat operations.
#[derive(Clone)]
pub struct ChatConnection {
    session: SessionHandle,
    generation: u64,
    connection_id: String,
    channel_id: String,
}

impl ChatConnection {
    pub fn new(session: SessionHandle, generation: u64, connection_id: String, channel_id: String) -> Self {
        Self { session, generation, connection_id, channel_id }
    }

    pub async fn follow(&self, follow: bool) -> Result<()> {
        self.request::<Value>("channel.view", json!({ "channelId": follow.then_some(&self.channel_id) })).await?;
        Ok(())
    }

    pub async fn history(&self, before: Option<&HistoryCursor>, use_id: bool) -> Result<Vec<Message>> {
        let mut payload = json!({ "channelId": self.channel_id });
        if let Some(cursor) = before {
            payload["before"] = json!(cursor.created_at);
            if use_id {
                payload["beforeId"] = json!(cursor.id);
            }
        }
        self.request("message.history", payload).await
    }

    pub async fn message_context(&self, id: &str) -> Result<Vec<Message>> {
        self.request("message.context", json!({ "channelId": self.channel_id, "messageId": id })).await
    }

    pub async fn pins(&self, before: Option<&PinCursor>) -> Result<PreviewPage<PinCursor>> {
        let mut payload = json!({ "channelId": self.channel_id });
        if let Some(cursor) = before {
            payload["before"] = json!(cursor);
        }
        self.request("message.pins", payload).await
    }

    pub async fn search(&self, query: &str, before: Option<&HistoryCursor>) -> Result<PreviewPage<HistoryCursor>> {
        let mut payload = json!({ "channelId": self.channel_id, "query": query });
        if let Some(cursor) = before {
            payload["before"] = json!(cursor);
        }
        self.request("message.search", payload).await
    }

    pub async fn send(&self, text: &str, html: Option<&str>, reply_to: Option<&str>, mentions: Option<&Mentions>, files: Vec<UploadFile>) -> Result<String> {
        let mut payload = json!({ "channelId": self.channel_id, "text": text });
        if let Some(html) = html {
            payload["html"] = json!(html);
        }
        if let Some(reply_to) = reply_to {
            payload["replyTo"] = json!(reply_to);
        }
        if let Some(mentions) = mentions.filter(|mentions| !mentions.accounts.is_empty() || !mentions.roles.is_empty()) {
            payload["mentions"] = json!(mentions);
        }
        let reply: SendReply = if files.is_empty() {
            self.request("message.send", payload).await?
        } else {
            payload["connectionId"] = json!(self.connection_id);
            payload["files"] = Value::Array(files.into_iter().map(|file| {
                json!({ "name": file.name, "data": STANDARD.encode(file.bytes) })
            }).collect());
            let token = self.session.tokens().access_token().await?;
            self.session.http().post("/api/v1/chat/attachments", &payload, Some(&token)).await?
        };
        Ok(reply.message_id)
    }

    /// Sends a sticker on its own.
    pub async fn send_sticker(&self, sticker_id: &str, reply_to: Option<&str>) -> Result<String> {
        let mut payload = json!({ "channelId": self.channel_id, "text": "", "stickerId": sticker_id });
        if let Some(reply_to) = reply_to {
            payload["replyTo"] = json!(reply_to);
        }
        let reply: SendReply = self.request("message.send", payload).await?;
        Ok(reply.message_id)
    }

    /// A link's card, fetched by the server. `None` when there is nothing to show; an error with
    /// status 404 means the server has link previews turned off.
    pub async fn link_preview(&self, url: &str) -> Result<Option<LinkPreview>> {
        self.session.link_preview(url).await
    }

    /// A link preview's image, fetched by the server so its host never sees this client.
    pub async fn link_preview_image(&self, url: &str) -> Result<Vec<u8>> {
        self.session.link_preview_image(url).await
    }
    /// Replaces a message's text, markup and mentions. An empty mention set clears the old ones.
    pub async fn edit(&self, id: &str, text: &str, html: Option<&str>, mentions: &Mentions) -> Result<()> {
        let mut payload = json!({ "messageId": id, "text": text, "mentions": mentions });
        if let Some(html) = html {
            payload["html"] = json!(html);
        }
        self.request::<Value>("message.edit", payload).await?;
        Ok(())
    }

    pub async fn download(&self, id: &str, index: usize, size: u64) -> Result<Vec<u8>> {
        let token = self.session.tokens().access_token().await?;
        let id = url::form_urlencoded::byte_serialize(id.as_bytes()).collect::<String>();
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("connectionId", &self.connection_id)
            .append_pair("index", &index.to_string())
            .finish();
        let path = format!("/api/v1/chat/attachments/{id}?{query}");
        // Allow the JSON wrapper and error bodies without accepting an unlimited response.
        let limit = size.div_ceil(3).saturating_mul(4).saturating_add(4096);
        let reply: DownloadReply = self.session.http().get_bounded(&path, &token, limit).await?;
        let bytes = STANDARD.decode(reply.data)
            .map_err(|_| Error::Protocol("The server sent an unreadable attachment.".into()))?;
        if bytes.len() as u64 != size {
            return Err(Error::Protocol("The downloaded file size did not match the message.".into()));
        }
        Ok(bytes)
    }

    pub async fn request<T: DeserializeOwned>(&self, kind: &str, payload: Value) -> Result<T> {
        let value = self.session.request_on(self.generation, kind, payload).await?;
        serde_json::from_value(value).map_err(|e| Error::Protocol(format!("Unexpected response to {kind}: {e}")))
    }
}

impl SessionHandle {
    /// Gets a link card through the authenticated server without needing an open channel.
    pub async fn link_preview(&self, url: &str) -> Result<Option<LinkPreview>> {
        #[derive(Deserialize)]
        struct Reply {
            preview: Option<LinkPreview>,
        }
        let token = self.tokens().access_token().await?;
        let path = crate::administration::query_path("/api/v1/chat/link-preview", &[("url", Some(url))]);
        let reply: Reply = self.http().get(&path, Some(&token)).await?;
        Ok(reply.preview)
    }

    /// A link preview's image, fetched by the server so its host never sees this client.
    pub async fn link_preview_image(&self, url: &str) -> Result<Vec<u8>> {
        #[derive(Deserialize)]
        struct Image {
            mime: String,
            data: String,
        }
        let token = self.tokens().access_token().await?;
        let path = crate::administration::query_path("/api/v1/chat/link-preview/image", &[("url", Some(url))]);
        let image: Image = self.http().get_bounded(&path, &token, 12 * 1024 * 1024).await?;
        if !matches!(image.mime.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/avif") {
            return Err(Error::Protocol("The preview image has an unsupported format.".into()));
        }
        STANDARD.decode(image.data).map_err(|_| Error::Protocol("The server sent an unreadable preview image.".into()))
    }
}

/// `LinkPreview` in the SDK's `types.ts`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkPreview {
    pub url: String,
    pub kind: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub site_name: Option<String>,
    pub image: Option<String>,
    pub theme_color: Option<String>,
    #[serde(default)]
    pub large_image: bool,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub video: Option<String>,
    #[serde(default)]
    pub post: Option<LinkPreviewPost>,
}

/// An X post (`LinkPreviewPost`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkPreviewPost {
    pub url: String,
    pub author_name: String,
    pub author_handle: String,
    pub author_avatar: Option<String>,
    pub text: String,
    pub published_at: Option<String>,
    pub replies: Option<u64>,
    pub reposts: Option<u64>,
    pub likes: Option<u64>,
    #[serde(default)]
    pub media: Vec<LinkPreviewMedia>,
    #[serde(default)]
    pub quote: Option<Box<LinkPreviewPost>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LinkPreviewMedia {
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    pub thumbnail: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendReply {
    message_id: String,
}

#[derive(Deserialize)]
struct DownloadReply {
    data: String,
}
