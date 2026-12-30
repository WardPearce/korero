//! Direct message requests scoped to an authenticated connection, as in sdk/src/session.ts.

pub mod crypto;

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{Error, Result, SessionHandle};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectPeer {
    pub account_id: String,
    pub display_name: String,
    pub public_key: String,
    pub own_public_key: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxEntry {
    pub account_id: String,
    pub display_name: String,
    pub last_message_at: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, Hash, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MessageRef {
    pub id: String,
    pub sender_id: String,
    pub recipient_id: String,
}

impl MessageRef {
    pub fn peer<'a>(&'a self, owner: &str) -> Option<&'a str> {
        if self.sender_id == owner && self.recipient_id != owner {
            Some(&self.recipient_id)
        } else if self.recipient_id == owner && self.sender_id != owner {
            Some(&self.sender_id)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectMessage {
    #[serde(flatten)]
    pub reference: MessageRef,
    pub created_at: Option<i64>,
    pub edited_at: Option<i64>,
    pub nonce: String,
    pub ciphertext: String,
    pub signature: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectPacket {
    pub account_id: String,
    pub id: String,
    pub nonce: String,
    pub ciphertext: String,
    pub signature: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectCursor {
    pub id: String,
    pub created_at: i64,
}

#[derive(Debug, Deserialize)]
pub struct DirectPage {
    pub messages: Vec<DirectMessage>,
    pub next: Option<DirectCursor>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactProof {
    pub account_id: String,
    pub nonce: String,
    pub signature: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    pub message_id: String,
    pub queued: bool,
}

#[derive(Clone)]
pub struct DirectConnection {
    session: SessionHandle,
    generation: u64,
    connection_id: String,
}

impl DirectConnection {
    pub fn new(session: SessionHandle, generation: u64, connection_id: String) -> Self {
        Self { session, generation, connection_id }
    }

    async fn request<T: DeserializeOwned>(&self, kind: &str, payload: Value) -> Result<T> {
        let value = self.session.request_on(self.generation, kind, payload).await?;
        serde_json::from_value(value).map_err(|error| Error::Protocol(format!("Unexpected response to {kind}: {error}")))
    }

    pub async fn peer(&self, account_id: &str) -> Result<DirectPeer> {
        let peer: DirectPeer = self.request("direct.peer", json!({ "accountId": account_id })).await?;
        if peer.account_id != account_id {
            return Err(Error::Protocol("The server returned a different contact.".into()));
        }
        Ok(peer)
    }

    pub async fn inbox(&self) -> Result<Vec<InboxEntry>> {
        self.request("direct.inbox", json!({})).await
    }

    pub async fn pending(&self) -> Result<Vec<DirectMessage>> {
        self.request("direct.pending", json!({})).await
    }

    /// Acknowledge only after the caller has persisted the decrypted messages.
    pub async fn acknowledge(&self, ids: &[String]) -> Result<()> {
        self.request::<Value>("direct.ack", json!({ "ids": ids })).await.map(drop)
    }

    pub async fn history(&self, account_id: &str, before: Option<&DirectCursor>) -> Result<DirectPage> {
        let mut payload = json!({ "accountId": account_id });
        if let Some(before) = before {
            payload["before"] = json!(before);
        }
        self.request("direct.history", payload).await
    }

    pub async fn send(&self, packet: &DirectPacket, files: &[Vec<u8>]) -> Result<Sent> {
        if files.is_empty() {
            return self.request("direct.send", json!(packet)).await;
        }
        let mut payload = json!(packet);
        payload["connectionId"] = json!(self.connection_id);
        payload["files"] = Value::Array(files.iter().map(|data| json!({ "data": STANDARD.encode(data) })).collect());
        let token = self.session.tokens().access_token().await?;
        self.session.http().post("/api/v1/direct/attachments", &payload, Some(&token)).await
    }

    pub async fn edit(&self, packet: &DirectPacket) -> Result<()> {
        self.request::<Value>("direct.edit", json!(packet)).await.map(drop)
    }

    pub async fn delete(&self, account_id: &str, id: &str) -> Result<()> {
        self.request::<Value>("direct.delete", json!({ "accountId": account_id, "id": id })).await.map(drop)
    }

    pub async fn block(&self, account_id: &str, blocked: bool) -> Result<()> {
        self.request::<Value>("direct.block", json!({ "accountId": account_id, "blocked": blocked })).await.map(drop)
    }

    pub async fn challenge(&self, account_id: &str, nonce: &str) -> Result<()> {
        self.request::<Value>("direct.contactChallenge", json!({ "accountId": account_id, "nonce": nonce })).await.map(drop)
    }

    pub async fn prove(&self, nonce: &str, signature: &str) -> Result<()> {
        self.request::<Value>("direct.contactProof", json!({ "nonce": nonce, "signature": signature })).await.map(drop)
    }

    pub async fn typing(&self, account_id: &str) -> Result<()> {
        self.request::<Value>("chat.typing", json!({ "accountId": account_id })).await.map(drop)
    }

    pub async fn download(&self, id: &str, index: usize, file: &crypto::DirectAttachment) -> Result<Vec<u8>> {
        #[derive(Deserialize)]
        struct Download { data: String }

        let token = self.session.tokens().access_token().await?;
        let id = url::form_urlencoded::byte_serialize(id.as_bytes()).collect::<String>();
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("connectionId", &self.connection_id)
            .append_pair("index", &index.to_string())
            .finish();
        let size = file.size.saturating_add(crypto::ATTACHMENT_OVERHEAD as u64);
        let limit = size.div_ceil(3).saturating_mul(4).saturating_add(4096);
        let reply: Download = self.session.http().get_bounded(&format!("/api/v1/direct/attachments/{id}?{query}"), &token, limit).await?;
        let data = STANDARD.decode(reply.data).map_err(|_| Error::Protocol("The server sent an unreadable attachment.".into()))?;
        if data.len() as u64 != size {
            return Err(Error::Protocol("The downloaded file size did not match the message.".into()));
        }
        crypto::decrypt_attachment(&file.key, &data)
    }
}
