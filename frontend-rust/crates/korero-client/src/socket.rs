//! One WebSocket connection: request IDs, response correlation, timeouts and incoming events.
//!
//! A `Wire` is a single connection lifecycle. Request IDs start at 1 and increase strictly. IDs
//! are allocated and queued under one lock, so they reach the server in order. A wire is never
//! reused after it closes; reconnecting makes a new one.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::channel::{mpsc as fmpsc, oneshot};
use futures::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::Connector;

use crate::error::{Error, Result};
use crate::origin::Origin;
use crate::protocol::{Event, ENVELOPE_VERSION};
use crate::trust::{client_config, Trust};

pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_PENDING: usize = 128;
/// Largest frame accepted from the server, as in the Electron client.
const MAX_INCOMING: usize = 256 * 1024;

/// What the reader task reports besides responses.
#[derive(Debug)]
pub enum WireEvent {
    Event(Event),
    Closed { code: Option<u16>, reason: String },
}

type Reply = oneshot::Sender<Result<Value>>;

struct Shared {
    next_id: u64,
    pending: HashMap<u64, Reply>,
    closed: Option<(Option<u16>, String)>,
    outgoing: fmpsc::UnboundedSender<Message>,
}

#[derive(Clone)]
pub struct Wire {
    shared: Arc<Mutex<Shared>>,
    max_bytes: usize,
}

fn closed_error(closed: &(Option<u16>, String)) -> Error {
    Error::Closed { code: closed.0, reason: closed.1.clone() }
}

impl Wire {
    /// Opens the socket over the same trust decision as HTTP. `max_bytes` is the server's
    /// `maxWebSocketBytes` limit for request envelopes.
    pub async fn connect(origin: &Origin, trust: Trust, max_bytes: usize) -> Result<(Wire, fmpsc::UnboundedReceiver<WireEvent>)> {
        let connector = Connector::Rustls(client_config(trust)?);
        let mut config = WebSocketConfig::default();
        config.max_message_size = Some(MAX_INCOMING);
        config.max_frame_size = Some(MAX_INCOMING);
        let url = origin.websocket_url();
        let connecting = tokio_tungstenite::connect_async_tls_with_config(url, Some(config), false, Some(connector));
        let (stream, _) = tokio::time::timeout(REQUEST_TIMEOUT, connecting)
            .await
            .map_err(|_| Error::Timeout)?
            .map_err(|error| match error {
                tokio_tungstenite::tungstenite::Error::Tls(tls) => Error::Trust(format!("The server's certificate was rejected: {tls}")),
                tokio_tungstenite::tungstenite::Error::Io(io) => Error::from_io(&io),
                other => Error::Network(other.to_string()),
            })?;
        let (mut sink, mut source) = stream.split();
        let (outgoing, mut queue) = fmpsc::unbounded::<Message>();
        let (events, receiver) = fmpsc::unbounded();
        let shared = Arc::new(Mutex::new(Shared { next_id: 0, pending: HashMap::new(), closed: None, outgoing }));

        tokio::spawn(async move {
            while let Some(message) = queue.next().await {
                let closing = matches!(message, Message::Close(_));
                if sink.send(message).await.is_err() || closing {
                    break;
                }
            }
            let _ = sink.close().await;
        });

        let reader = shared.clone();
        tokio::spawn(async move {
            let mut close: (Option<u16>, String) = (None, "The connection ended.".into());
            while let Some(message) = source.next().await {
                match message {
                    Ok(Message::Text(text)) => {
                        let frame: Option<Value> = serde_json::from_str(text.as_str()).ok();
                        let valid = frame.as_ref().is_some_and(|f| {
                            f.get("version").and_then(Value::as_u64) == Some(ENVELOPE_VERSION as u64) && f.get("type").is_some_and(Value::is_string)
                        });
                        let Some(frame) = frame.filter(|_| valid) else {
                            close = (None, "The server sent an invalid signaling message.".into());
                            break;
                        };
                        dispatch(&reader, &events, frame);
                    }
                    Ok(Message::Close(frame)) => {
                        close = frame.map(|f| (Some(u16::from(f.code)), f.reason.to_string())).unwrap_or((None, String::new()));
                        break;
                    }
                    Ok(Message::Binary(_)) => {
                        close = (None, "The server sent an unexpected binary frame.".into());
                        break;
                    }
                    Ok(_) => {}
                    Err(error) => {
                        close = (None, error.to_string());
                        break;
                    }
                }
            }
            let pending = {
                let mut shared = reader.lock().unwrap();
                shared.closed = Some(close.clone());
                shared.outgoing.close_channel();
                std::mem::take(&mut shared.pending)
            };
            for (_, reply) in pending {
                let _ = reply.send(Err(closed_error(&close)));
            }
            let _ = events.unbounded_send(WireEvent::Closed { code: close.0, reason: close.1 });
        });

        Ok((Wire { shared, max_bytes }, receiver))
    }

    /// Sends a request and waits for its response. Returns the request ID with the payload so
    /// callers can order results from concurrent requests.
    pub async fn request(&self, kind: &str, payload: Value) -> Result<(u64, Value)> {
        let (reply, response) = oneshot::channel();
        let id = {
            let mut shared = self.shared.lock().unwrap();
            if let Some(closed) = &shared.closed {
                return Err(closed_error(closed));
            }
            if shared.pending.len() >= MAX_PENDING {
                return Err(Error::Protocol("Too many pending server requests.".into()));
            }
            let id = shared.next_id + 1;
            let envelope = json!({ "version": ENVELOPE_VERSION, "id": id, "type": kind, "payload": payload }).to_string();
            if envelope.len() > self.max_bytes {
                return Err(Error::Protocol("Request exceeds the server's message limit.".into()));
            }
            shared.next_id = id;
            shared.pending.insert(id, reply);
            if shared.outgoing.unbounded_send(Message::text(envelope)).is_err() {
                shared.pending.remove(&id);
                return Err(Error::Closed { code: None, reason: "The connection is closing.".into() });
            }
            id
        };
        match tokio::time::timeout(REQUEST_TIMEOUT, response).await {
            Ok(Ok(result)) => result.map(|value| (id, value)),
            Ok(Err(_)) => Err(Error::Closed { code: None, reason: "The connection ended.".into() }),
            Err(_) => {
                self.shared.lock().unwrap().pending.remove(&id);
                Err(Error::Timeout)
            }
        }
    }

    pub async fn rpc(&self, kind: &str, payload: Value) -> Result<Value> {
        self.request(kind, payload).await.map(|(_, value)| value)
    }

    pub fn is_closed(&self) -> bool {
        self.shared.lock().unwrap().closed.is_some()
    }

    /// Closes the connection with a normal close frame.
    pub fn close(&self) {
        let shared = self.shared.lock().unwrap();
        let _ = shared.outgoing.unbounded_send(Message::Close(Some(CloseFrame { code: CloseCode::Normal, reason: "".into() })));
    }
}

fn dispatch(shared: &Mutex<Shared>, events: &fmpsc::UnboundedSender<WireEvent>, mut frame: Value) {
    let kind = frame["type"].as_str().unwrap_or_default().to_owned();
    if kind == "response" {
        let Some(id) = frame.get("id").and_then(Value::as_u64) else { return };
        let Some(reply) = shared.lock().unwrap().pending.remove(&id) else { return };
        let result = if frame.get("success").and_then(Value::as_bool) == Some(true) {
            Ok(frame.get_mut("payload").map(Value::take).unwrap_or(Value::Null))
        } else {
            Err(Error::from_body(None, &frame))
        };
        let _ = reply.send(result);
    } else {
        let payload = frame.get_mut("payload").map(Value::take).unwrap_or(Value::Null);
        let _ = events.unbounded_send(WireEvent::Event(Event { kind, payload }));
    }
}
