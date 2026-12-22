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
/// Attachments travel as base64 JSON and may need longer than other requests.
pub const ATTACHMENT_TIMEOUT: Duration = Duration::from_secs(120);

pub(crate) fn trusted_client(trust: Trust, timeout: Duration) -> Result<reqwest::Client> {
    let tls = client_config(trust)?;
    reqwest::Client::builder()
        .tls_backend_preconfigured((*tls).clone())
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(timeout)
        .connect_timeout(timeout)
        .user_agent(concat!("korero-native/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| Error::Trust(format!("Could not prepare the TLS connection: {e}")))
}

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
        let client = trusted_client(trust, REQUEST_TIMEOUT)?;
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
        self.request_json(method, path, body, token, None).await
    }

    pub(crate) async fn get_bounded<T: DeserializeOwned>(&self, path: &str, token: &str, max_bytes: u64) -> Result<T> {
        self.request_json(Method::GET, path, None::<&()>, Some(token), Some(max_bytes)).await
    }

    async fn request_json<T: DeserializeOwned>(&self, method: Method, path: &str, body: Option<&impl Serialize>, token: Option<&str>, limit: Option<u64>) -> Result<T> {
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
        let mut response = request.send().await?;
        let status = response.status();
        let bytes = if let Some(limit) = limit {
            let too_large = || Error::Protocol("The attachment response exceeded its declared size.".into());
            if response.content_length().is_some_and(|length| length > limit) {
                return Err(too_large());
            }
            let mut data = Vec::new();
            while let Some(chunk) = response.chunk().await? {
                if data.len() as u64 + chunk.len() as u64 > limit {
                    return Err(too_large());
                }
                data.extend_from_slice(&chunk);
            }
            data.into()
        } else {
            response.bytes().await?
        };
        if limit.is_some() && status.is_success() && !bytes.is_empty() {
            return serde_json::from_slice(&bytes).map_err(|e| Error::Protocol(format!("Unexpected response from {path}: {e}")));
        }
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

    pub async fn patch<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize, token: Option<&str>) -> Result<T> {
        self.request(Method::PATCH, path, Some(body), token).await
    }

    pub async fn delete<T: DeserializeOwned>(&self, path: &str, body: Option<&impl Serialize>, token: Option<&str>) -> Result<T> {
        self.request(Method::DELETE, path, body, token).await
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

    /// Replaces the account's profile picture with a PNG (at most 192 pixels per side and
    /// 192 KiB), or removes it with `None`. Returns the new picture revision.
    pub async fn update_picture(&self, token: &str, png: Option<&[u8]>) -> Result<Option<String>> {
        use base64::Engine;
        let data = png.map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes));
        let body = serde_json::json!({ "data": data });
        let reply: PictureReply = self.request(Method::PATCH, "/api/v1/account/picture", Some(&body), Some(token)).await?;
        Ok(reply.avatar_id)
    }

    /// An account's profile picture as PNG bytes, if it has one.
    pub async fn picture(&self, token: &str, account_id: &str) -> Result<Option<Vec<u8>>> {
        use base64::Engine;
        let path = format!("/api/v1/account/picture/{}", url::form_urlencoded::byte_serialize(account_id.as_bytes()).collect::<String>());
        let reply: PictureReply = self.get(&path, Some(token)).await?;
        match reply.data {
            Some(data) => base64::engine::general_purpose::STANDARD
                .decode(data)
                .map(Some)
                .map_err(|_| Error::Protocol("The server sent an unreadable profile picture.".into())),
            None => Ok(None),
        }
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

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PictureReply {
    #[serde(default)]
    avatar_id: Option<String>,
    #[serde(default)]
    data: Option<String>,
}
