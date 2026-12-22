use anyhow::{Context, Result};
use korero_client::SessionHandle;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};

/// A screen-sharing or camera room on a particular authenticated Korero connection.
#[derive(Clone)]
pub struct Room {
    session: SessionHandle,
    generation: u64,
    channel: String,
    /// Camera transports are separate from screen ones on the server, with their own limits.
    camera: bool,
}

impl Room {
    pub fn new(session: SessionHandle, generation: u64, channel: String) -> Self {
        Self {
            session,
            generation,
            channel,
            camera: false,
        }
    }

    /// The camera room in the same channel: transports carry `videoSource: "camera"`.
    pub fn camera(session: SessionHandle, generation: u64, channel: String) -> Self {
        Self {
            camera: true,
            ..Self::new(session, generation, channel)
        }
    }

    pub(crate) async fn request<T: DeserializeOwned>(&self, kind: &str, payload: Value) -> Result<T> {
        let response = self
            .session
            .request_in_channel(self.generation, &self.channel, kind, payload)
            .await
            .with_context(|| format!("Screen sharing request {kind} failed"))?;
        serde_json::from_value(response).with_context(|| format!("Invalid response to {kind}"))
    }

    pub(crate) async fn capabilities(&self) -> Result<Capabilities> {
        self.request("media.capabilities", json!({ "kind": "video" })).await
    }

    pub(crate) async fn transport(&self, direction: &str) -> Result<Transport> {
        let room = self.clone();
        let direction = direction.to_owned();
        // An abandoned caller still lets the create finish. Dropping its result closes the
        // transport even if the stop action arrived before the server sent back the ID.
        tokio::spawn(async move {
            let mut payload = json!({ "direction": direction, "kind": "video" });
            if room.camera {
                payload["videoSource"] = json!("camera");
            }
            let options = room.request("media.transport.create", payload).await?;
            Ok(Transport {
                room,
                runtime: tokio::runtime::Handle::current(),
                options,
                closed: false,
            })
        })
        .await?
    }

    async fn close_transport(&self, id: &str) {
        let _ = self
            .session
            .request_on(self.generation, "media.transport.close", json!({ "transportId": id }))
            .await;
    }
}

/// One transport owns all its producers/consumers on the router. Closing it also cleans up a
/// partially negotiated stream. In-flight create requests are awaited by the media worker.
pub(crate) struct Transport {
    room: Room,
    runtime: tokio::runtime::Handle,
    pub options: TransportOptions,
    closed: bool,
}

impl Transport {
    pub async fn request<T: DeserializeOwned>(&self, kind: &str, mut payload: Value) -> Result<T> {
        if matches!(
            kind,
            "media.transport.connect" | "media.producer.create" | "media.consumer.create"
        ) {
            payload["transportId"] = json!(self.options.id);
        }
        self.room.request(kind, payload).await
    }

    pub async fn close(mut self) {
        self.room.close_transport(&self.options.id).await;
        self.closed = true;
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        if !self.closed {
            let room = self.room.clone();
            let id = self.options.id.clone();
            self.runtime.spawn(async move { room.close_transport(&id).await });
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Capabilities {
    pub codecs: Vec<CodecCapability>,
    #[serde(default)]
    pub ice_servers: Vec<IceServer>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CodecCapability {
    pub kind: String,
    pub preferred_payload_type: u8,
    #[serde(flatten)]
    pub codec: RtpCodec,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RtpCodec {
    pub mime_type: String,
    pub clock_rate: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<u8>,
    #[serde(default)]
    pub parameters: serde_json::Map<String, Value>,
    #[serde(default)]
    pub rtcp_feedback: Vec<Feedback>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub(crate) struct Feedback {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub parameter: String,
}

#[derive(Deserialize)]
pub(crate) struct IceServer {
    pub urls: IceUrls,
    pub username: Option<String>,
    pub credential: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum IceUrls {
    Single(String),
    Multiple(Vec<String>),
}

impl IceUrls {
    pub fn urls(&self) -> &[String] {
        match self {
            Self::Single(url) => std::slice::from_ref(url),
            Self::Multiple(urls) => urls,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TransportOptions {
    pub id: String,
    pub ice_parameters: IceParameters,
    pub ice_candidates: Vec<Candidate>,
    pub dtls_parameters: DtlsParameters,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct IceParameters {
    pub username_fragment: String,
    pub password: String,
    pub ice_lite: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Candidate {
    pub foundation: String,
    pub priority: u32,
    pub ip: Option<String>,
    pub address: Option<String>,
    pub protocol: String,
    pub port: u16,
    #[serde(rename = "type")]
    pub kind: String,
    pub tcp_type: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct DtlsParameters {
    pub fingerprints: Vec<Fingerprint>,
}

#[derive(Deserialize)]
pub(crate) struct Fingerprint {
    pub algorithm: String,
    pub value: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Consumer {
    pub id: String,
    pub kind: String,
    pub rtp_parameters: RtpParameters,
}

#[derive(Clone, Deserialize)]
pub(crate) struct RtpParameters {
    pub codecs: Vec<ConsumerCodec>,
    pub encodings: Vec<Encoding>,
}

#[derive(Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConsumerCodec {
    pub payload_type: u8,
    #[serde(flatten)]
    pub codec: RtpCodec,
}

#[derive(Clone, Deserialize)]
pub(crate) struct Encoding {
    pub ssrc: u32,
}

#[derive(Deserialize)]
pub(crate) struct Id {
    pub id: String,
}
