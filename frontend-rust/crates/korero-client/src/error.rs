use std::fmt;

/// Protocol error codes from `docs/protocol.md`. Control flow uses these, never the message text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    InvalidRequest,
    VersionUnsupported,
    AuthFailed,
    Forbidden,
    NotFound,
    Conflict,
    RefreshRetry,
    Limit,
    RateLimited,
    Unavailable,
    Internal,
    Other(String),
}

impl ErrorCode {
    pub fn parse(code: &str) -> Self {
        match code {
            "INVALID_REQUEST" => Self::InvalidRequest,
            "VERSION_UNSUPPORTED" => Self::VersionUnsupported,
            "AUTH_FAILED" => Self::AuthFailed,
            "FORBIDDEN" => Self::Forbidden,
            "NOT_FOUND" => Self::NotFound,
            "CONFLICT" => Self::Conflict,
            "REFRESH_RETRY" => Self::RefreshRetry,
            "LIMIT" => Self::Limit,
            "RATE_LIMITED" => Self::RateLimited,
            "UNAVAILABLE" => Self::Unavailable,
            "INTERNAL" => Self::Internal,
            other => Self::Other(other.to_owned()),
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::InvalidRequest => "INVALID_REQUEST",
            Self::VersionUnsupported => "VERSION_UNSUPPORTED",
            Self::AuthFailed => "AUTH_FAILED",
            Self::Forbidden => "FORBIDDEN",
            Self::NotFound => "NOT_FOUND",
            Self::Conflict => "CONFLICT",
            Self::RefreshRetry => "REFRESH_RETRY",
            Self::Limit => "LIMIT",
            Self::RateLimited => "RATE_LIMITED",
            Self::Unavailable => "UNAVAILABLE",
            Self::Internal => "INTERNAL",
            Self::Other(code) => code,
        };
        f.write_str(text)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The server answered with a structured error.
    #[error("{message}")]
    Server { code: ErrorCode, message: String, status: Option<u16> },
    /// The address could not be parsed as a Korero server origin.
    #[error("{0}")]
    InvalidAddress(String),
    /// The server's certificate or identity is not the one the user approved.
    #[error("{0}")]
    Trust(String),
    /// The identity key or export is malformed, or the passphrase is wrong.
    #[error("{0}")]
    Identity(String),
    /// The server sent something this client cannot interpret.
    #[error("{0}")]
    Protocol(String),
    /// The server only speaks protocol versions older than 2.
    #[error("This server runs an older version of Korero. Ask its admin to update it.")]
    ServerOutdated,
    #[error("The server request timed out.")]
    Timeout,
    /// The connection closed. `code` is the WebSocket close code when one was received.
    #[error("The server connection closed{}.", .code.map(|c| format!(" ({c})")).unwrap_or_default())]
    Closed { code: Option<u16>, reason: String },
    #[error("Connect to a server first.")]
    NotConnected,
    /// A request was overtaken by a newer connection or channel, so its result no longer applies.
    #[error("{0}")]
    Stale(&'static str),
    #[error("Could not reach the server: {0}")]
    Network(String),
}

impl Error {
    pub fn code(&self) -> Option<&ErrorCode> {
        match self {
            Error::Server { code, .. } => Some(code),
            _ => None,
        }
    }

    pub fn is_code(&self, expected: ErrorCode) -> bool {
        self.code() == Some(&expected)
    }

    pub(crate) fn from_body(status: Option<u16>, body: &serde_json::Value) -> Self {
        let detail = body.get("error").unwrap_or(body);
        let code = detail.get("code").and_then(|c| c.as_str());
        let message = detail
            .get("message")
            .and_then(|m| m.as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| match status {
                Some(status) => format!("The request failed with HTTP {status}."),
                None => "The server rejected the request.".to_owned(),
            });
        match code {
            Some(code) => Error::Server { code: ErrorCode::parse(code), message, status },
            None => Error::Protocol(message),
        }
    }
}

/// Finds a rustls error anywhere in a chain, including inside (nested) `io::Error`s, whose
/// `source()` skips the error they wrap.
fn find_tls<'a>(error: &'a (dyn std::error::Error + 'static)) -> Option<&'a rustls::Error> {
    if let Some(tls) = error.downcast_ref::<rustls::Error>() {
        return Some(tls);
    }
    if let Some(inner) = error.downcast_ref::<std::io::Error>().and_then(|io| io.get_ref()) {
        if let Some(tls) = find_tls(inner) {
            return Some(tls);
        }
    }
    error.source().and_then(find_tls)
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            return Error::Timeout;
        }
        // reqwest hides the TLS cause; surface it so trust failures read as such.
        if let Some(tls) = find_tls(&error) {
            return Error::Trust(format!("The server's certificate was rejected: {tls}"));
        }
        Error::Network(error.without_url().to_string())
    }
}

impl Error {
    pub(crate) fn from_io(error: &std::io::Error) -> Self {
        match find_tls(error) {
            Some(tls) => Error::Trust(format!("The server's certificate was rejected: {tls}")),
            None => Error::Network(error.to_string()),
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
