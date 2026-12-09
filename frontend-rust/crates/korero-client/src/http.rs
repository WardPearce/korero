//! HTTPS requests to one server, over the TLS configuration chosen by the trust decision.

use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::error::{Error, Result};
use crate::origin::Origin;
use crate::protocol::{Account, AccountSession, Capabilities, ConnectionTicket, Credentials, ServerInfo};
use crate::trust::{client_config, Trust};

pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
/// Attachments travel as base64 JSON, up to 32 MiB decoded.
pub const ATTACHMENT_TIMEOUT: Duration = Duration::from_secs(120);

/// HTTP access to one server. Cloning shares the connection pool.
#[derive(Clone)]
pub struct ServerHttp {
    origin: Origin,
    trust: Trust,
    client: reqwest::Client,
}

impl std::fmt::Debug for ServerHttp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerHttp").field("origin", &self.origin).field("trust", &self.trust).finish()
    }
}

impl ServerHttp {
    pub fn new(origin: Origin, trust: Trust) -> Result<Self> {
        let tls = client_config(trust)?;
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured((*tls).clone())
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(REQUEST_TIMEOUT)
            .connect_timeout(REQUEST_TIMEOUT)
            .user_agent(concat!("korero-native/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| Error::Trust(format!("Could not prepare the TLS connection: {e}")))?;
        Ok(ServerHttp { origin, trust, client })
    }

    pub fn origin(&self) -> &Origin {
        &self.origin
    }

    pub fn trust(&self) -> Trust {
        self.trust
    }

    /// Sends a request to an `/api/v1/` path. `token` is an access token, never logged.
    pub async fn request<T: DeserializeOwned>(&self, method: Method, path: &str, body: Option<&impl Serialize>, token: Option<&str>) -> Result<T> {
        if !path.starts_with("/api/v1/") {
            return Err(Error::Protocol("Invalid API path for this server.".into()));
        }
        let mut request = self.client.request(method, format!("{}{}", self.origin, path)).header("accept", "application/json");
        if path.starts_with("/api/v1/chat/attachments") || path.starts_with("/api/v1/direct/attachments") {
            request = request.timeout(ATTACHMENT_TIMEOUT);
        }
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await?;
        let status = response.status();
        let bytes = response.bytes().await?;
        let value: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).map_err(|_| Error::Protocol(format!("The server sent an unreadable response (HTTP {}).", status.as_u16())))?
        };
        if !status.is_success() {
            return Err(Error::from_body(Some(status.as_u16()), &value));
        }
        serde_json::from_value(value).map_err(|e| Error::Protocol(format!("Unexpected response from {path}: {e}")))
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str, token: Option<&str>) -> Result<T> {
        self.request(Method::GET, path, None::<&()>, token).await
    }

    pub async fn post<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize, token: Option<&str>) -> Result<T> {
        self.request(Method::POST, path, Some(body), token).await
    }

    pub async fn server_info(&self) -> Result<ServerInfo> {
        self.get("/api/v1/server/info", None).await
    }

    /// With a token, the response also carries the ICE servers.
    pub async fn capabilities(&self, token: Option<&str>) -> Result<Capabilities> {
        self.get("/api/v1/server/capabilities", token).await
    }

    pub async fn refresh(&self, refresh_token: &str) -> Result<Credentials> {
        self.post("/api/v1/auth/refresh", &serde_json::json!({ "refreshToken": refresh_token }), None).await
    }

    pub async fn connection_ticket(&self, token: &str) -> Result<ConnectionTicket> {
        self.post("/api/v1/auth/connection-ticket", &serde_json::json!({}), Some(token)).await
    }

    pub async fn logout(&self, token: &str) -> Result<()> {
        let _: Value = self.request(Method::POST, "/api/v1/auth/logout", None::<&()>, Some(token)).await?;
        Ok(())
    }

    /// Renames the signed-in account on this server. The server trims surrounding whitespace.
    pub async fn update_account(&self, token: &str, display_name: &str) -> Result<Account> {
        let body = serde_json::json!({ "displayName": display_name });
        self.request(Method::PATCH, "/api/v1/account", Some(&body), Some(token)).await
    }

    pub async fn sessions(&self, token: &str) -> Result<Vec<AccountSession>> {
        self.get("/api/v1/account/sessions", Some(token)).await
    }

    pub async fn revoke_session(&self, token: &str, session_id: &str) -> Result<()> {
        let path = format!("/api/v1/account/sessions/{}", url::form_urlencoded::byte_serialize(session_id.as_bytes()).collect::<String>());
        let _: Value = self.request(Method::DELETE, &path, None::<&()>, Some(token)).await?;
        Ok(())
    }

    /// Checks `/ready`, outside `/api/v1/`, for tests and diagnostics.
    pub async fn ready(&self) -> Result<bool> {
        let response = self.client.get(format!("{}/ready", self.origin)).send().await?;
        Ok(response.status() == StatusCode::OK)
    }
}
