use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{ensure, Context, Result};
use futures::{SinkExt, StreamExt};
use reqwest::{redirect, Client, Method};
use rustls::ClientConfig;
use serde::Serialize;
use tauri::ipc::{Channel, InvokeBody, Request, Response};
use tauri::State;
use tokio::sync::{mpsc, oneshot, Semaphore};
use tokio_tungstenite::{tungstenite::{protocol::WebSocketConfig, Message}, Connector};
use url::Url;

use crate::{display, trust::{client_config, probe, CertificateContact, Trust}, CommandResult};

const SOCKET_LIMIT: usize = 256 * 1024;
const HTTP_LIMIT: usize = 64 * 1024 * 1024;
const HOSTED_LIMIT: usize = 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone)]
struct Server {
    http: Client,
    tls: Arc<ClientConfig>,
}

impl Server {
    fn new(trust: Trust) -> Result<Self> {
        let tls = client_config(trust)?;
        let http = Client::builder()
            .tls_backend_preconfigured((*tls).clone())
            .redirect(redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .no_proxy()
            .build()?;
        Ok(Self { http, tls })
    }
}

struct Socket {
    outgoing: mpsc::Sender<String>,
    _stop: oneshot::Sender<()>,
}

#[derive(Clone)]
pub struct ServerTransport {
    contacts: Arc<Mutex<HashMap<String, CertificateContact>>>,
    servers: Arc<Mutex<HashMap<String, Server>>>,
    sockets: Arc<Mutex<HashMap<u64, Socket>>>,
    requests: Arc<Semaphore>,
}

impl Default for ServerTransport {
    fn default() -> Self {
        Self {
            contacts: Default::default(),
            servers: Default::default(),
            sockets: Default::default(),
            requests: Arc::new(Semaphore::new(32)),
        }
    }
}

impl ServerTransport {
    pub fn close_sockets(&self) {
        self.sockets.lock().unwrap().clear();
    }

    fn server(&self, origin: &str) -> Result<Server> {
        self.servers.lock().unwrap().get(origin).cloned().context("Approve the server certificate first")
    }
}

fn https_url(raw: &str) -> Result<Url> {
    ensure!(raw.len() <= 8192, "Invalid server URL");
    let url = Url::parse(raw)?;
    ensure!(
        url.scheme() == "https" && url.host().is_some() && url.username().is_empty() &&
            url.password().is_none() && url.fragment().is_none(),
        "Invalid server URL"
    );
    Ok(url)
}

fn origin_url(raw: &str) -> Result<Url> {
    let url = https_url(raw)?;
    ensure!(url.origin().ascii_serialization() == raw, "Invalid server origin");
    Ok(url)
}

#[tauri::command]
pub async fn inspect_server(address: String, state: State<'_, ServerTransport>) -> CommandResult<CertificateContact> {
    async {
        let _slot = state.requests.try_acquire()?;
        let contact = probe(&origin_url(&address)?).await?;
        let mut contacts = state.contacts.lock().unwrap();
        if contacts.len() >= 128 { contacts.clear(); }
        contacts.insert(address, contact.clone());
        Ok(contact)
    }.await.map_err(display)
}

#[tauri::command]
pub fn prepare_server(origin: String, fingerprint: Option<String>, state: State<'_, ServerTransport>) -> CommandResult<String> {
    (|| {
        let contact = state.contacts.lock().unwrap().remove(&origin).context("Check the server certificate first")?;
        let trust = match fingerprint {
            None if contact.publicly_trusted => Trust::Public,
            Some(pin) if pin == contact.fingerprint.display() || pin == contact.legacy_fingerprint => {
                Trust::Pinned { fingerprint: contact.fingerprint }
            }
            _ => anyhow::bail!("Review the server certificate before connecting"),
        };
        state.servers.lock().unwrap().insert(origin.clone(), Server::new(trust)?);
        Ok(origin)
    })().map_err(display)
}

#[derive(Serialize)]
struct HttpReply {
    status: u16,
    headers: HashMap<String, String>,
}

async fn bounded_body(response: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
    let mut response = response;
    ensure!(response.content_length().is_none_or(|size| size <= limit as u64), "Server response is too large");
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(bytes.len() + chunk.len() <= limit, "Server response is too large");
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn http_request<'a>(request: &'a Request<'_>) -> Result<(&'a [u8], Url, Method, Duration)> {
    let headers = request.headers();
    let body = match request.body() {
        InvokeBody::Raw(body) => body.as_slice(),
        InvokeBody::Json(value) if value.is_null() => &[],
        _ => anyhow::bail!("Expected a binary request body"),
    };
    ensure!(body.len() <= HTTP_LIMIT, "Server request is too large");
    let url = https_url(headers.get("korero-url").context("Missing server URL")?.to_str()?)?;
    ensure!(url.path().starts_with("/api/v1/"), "Invalid server API path");
    let method = Method::from_bytes(headers.get("korero-method").context("Missing HTTP method")?.as_bytes())?;
    ensure!(matches!(method, Method::GET | Method::HEAD | Method::POST | Method::PUT | Method::PATCH | Method::DELETE),
        "Unsupported HTTP method");
    let milliseconds: u64 = headers.get("korero-timeout").context("Missing timeout")?.to_str()?.parse()?;
    Ok((body, url, method, Duration::from_millis(milliseconds.clamp(1_000, 120_000))))
}

#[tauri::command]
pub async fn server_request(request: Request<'_>, state: State<'_, ServerTransport>) -> CommandResult<Response> {
    async {
        let _slot = state.requests.try_acquire()?;
        let (body, url, method, deadline) = http_request(&request)?;
        let server = state.server(&url.origin().ascii_serialization())?;
        let mut outgoing = server.http.request(method, url).timeout(deadline);
        for header in ["accept", "authorization", "content-type"] {
            if let Some(value) = request.headers().get(format!("korero-{header}")) {
                outgoing = outgoing.header(header, value.to_str()?);
            }
        }
        if !body.is_empty() { outgoing = outgoing.body(body.to_vec()); }
        let response = outgoing.send().await?;
        let info = HttpReply {
            status: response.status().as_u16(),
            headers: response.headers().get("content-type").and_then(|value| value.to_str().ok())
                .map(|value| HashMap::from([("content-type".to_owned(), value.to_owned())])).unwrap_or_default(),
        };
        let header = serde_json::to_vec(&info)?;
        let body = bounded_body(response, HTTP_LIMIT).await?;
        let mut packet = Vec::with_capacity(4 + header.len() + body.len());
        packet.extend_from_slice(&(header.len() as u32).to_le_bytes());
        packet.extend_from_slice(&header);
        packet.extend_from_slice(&body);
        Ok(Response::new(packet))
    }.await.map_err(display)
}

#[derive(Serialize)]
pub struct HostedReply {
    status: u16,
    body: String,
}

#[tauri::command]
pub async fn hosted_account_request(origin: String, action: String, body: String, state: State<'_, ServerTransport>) -> CommandResult<HostedReply> {
    async {
        let _slot = state.requests.try_acquire()?;
        let mut url = origin_url(&origin)?;
        ensure!(matches!(action.as_str(), "register" | "login" | "update" | "recovery/setup" | "recovery/read" | "recovery/reset")
            && body.len() <= HOSTED_LIMIT, "Invalid hosted account request");
        url.set_path(&format!("/api/v1/hosted-account/{action}"));
        let server = state.server(&origin).or_else(|_| Server::new(Trust::Public))?;
        let response = server.http.post(url).timeout(Duration::from_secs(10))
            .header("content-type", "application/json").body(body).send().await?;
        let status = response.status().as_u16();
        Ok(HostedReply { status, body: String::from_utf8(bounded_body(response, HOSTED_LIMIT).await?)? })
    }.await.map_err(display)
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SocketEvent {
    Open,
    Message { data: String },
    Error,
    Close { code: Option<u16>, reason: Option<String> },
}

#[tauri::command]
pub fn socket_open(id: u64, url: String, events: Channel<SocketEvent>, state: State<'_, ServerTransport>) -> CommandResult<()> {
    (|| {
        let url = url.strip_prefix("wss://").context("Invalid WebSocket URL")?;
        let url = https_url(&format!("https://{url}"))?;
        ensure!(url.path() == "/api/v1/ws" && url.query().is_none(), "Invalid WebSocket endpoint");
        let server = state.server(&url.origin().ascii_serialization())?;
        let url = format!("wss://{}", &url.as_str()["https://".len()..]);
        let (outgoing, rx) = mpsc::channel(64);
        let (stop, stopped) = oneshot::channel();
        {
            let mut sockets = state.sockets.lock().unwrap();
            ensure!(id > 0 && sockets.len() < 128 && !sockets.contains_key(&id), "Invalid WebSocket ID");
            sockets.insert(id, Socket { outgoing: outgoing.clone(), _stop: stop });
        }
        let sockets = state.sockets.clone();
        tauri::async_runtime::spawn(async move {
            let result = run_socket(url, server, &events, rx, stopped).await;
            let (code, reason) = match result {
                Ok(close) => close,
                Err(_) => {
                    let _ = events.send(SocketEvent::Error);
                    (None, None)
                }
            };
            let mut sockets = sockets.lock().unwrap();
            if sockets.get(&id).is_some_and(|socket| socket.outgoing.same_channel(&outgoing)) {
                sockets.remove(&id);
            }
            drop(sockets);
            let _ = events.send(SocketEvent::Close { code, reason });
        });
        Ok(())
    })().map_err(display)
}

async fn run_socket(
    url: String,
    server: Server,
    events: &Channel<SocketEvent>,
    mut outgoing: mpsc::Receiver<String>,
    mut stop: oneshot::Receiver<()>,
) -> Result<(Option<u16>, Option<String>)> {
    let config = WebSocketConfig::default()
        .max_frame_size(Some(SOCKET_LIMIT))
        .max_message_size(Some(SOCKET_LIMIT));
    let handshake = tokio_tungstenite::connect_async_tls_with_config(url, Some(config), false, Some(Connector::Rustls(server.tls)));
    let (mut socket, _) = tokio::select! {
        _ = &mut stop => return Ok((None, None)),
        result = tokio::time::timeout(CONNECT_TIMEOUT, handshake) => result??,
    };
    events.send(SocketEvent::Open)?;
    loop {
        tokio::select! {
            _ = &mut stop => {
                let _ = tokio::time::timeout(Duration::from_millis(300), socket.close(None)).await;
                return Ok((None, None));
            }
            Some(data) = outgoing.recv() => {
                tokio::time::timeout(CONNECT_TIMEOUT, socket.send(Message::Text(data.into()))).await??;
            }
            incoming = socket.next() => match incoming.transpose()? {
                Some(Message::Text(data)) => events.send(SocketEvent::Message { data: data.to_string() })?,
                Some(Message::Close(close)) => return Ok(close.map(|frame| (Some(frame.code.into()), Some(frame.reason.to_string()))).unwrap_or_default()),
                Some(Message::Ping(_)) => tokio::time::timeout(CONNECT_TIMEOUT, socket.flush()).await??,
                None => return Ok((None, None)),
                _ => {}
            }
        }
    }
}

#[tauri::command]
pub fn socket_send(id: u64, data: String, state: State<'_, ServerTransport>) -> CommandResult<()> {
    (|| {
        ensure!(data.len() <= SOCKET_LIMIT, "WebSocket message is too large");
        let sockets = state.sockets.lock().unwrap();
        let socket = sockets.get(&id).context("WebSocket closed")?;
        socket.outgoing.try_send(data).map_err(|_| anyhow::anyhow!("WebSocket closed or overloaded"))?;
        Ok(())
    })().map_err(display)
}

#[tauri::command]
pub fn socket_close(id: u64, state: State<'_, ServerTransport>) {
    state.sockets.lock().unwrap().remove(&id);
}
