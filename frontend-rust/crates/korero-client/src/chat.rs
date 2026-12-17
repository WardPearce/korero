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

#[derive(Clone, Debug, Default, Deserialize)]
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

    pub async fn send(&self, text: &str, html: Option<&str>, reply_to: Option<&str>, files: Vec<UploadFile>) -> Result<String> {
        let mut payload = json!({ "channelId": self.channel_id, "text": text });
        if let Some(html) = html {
            payload["html"] = json!(html);
        }
        if let Some(reply_to) = reply_to {
            payload["replyTo"] = json!(reply_to);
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

    /// Replaces a message's text and markup. An empty mention set clears the old mentions.
    pub async fn edit(&self, id: &str, text: &str, html: Option<&str>) -> Result<()> {
        let mut payload = json!({ "messageId": id, "text": text, "mentions": { "accounts": [], "roles": [] } });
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendReply {
    message_id: String,
}

#[derive(Deserialize)]
struct DownloadReply {
    data: String,
}
