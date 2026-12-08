//! Server addresses, following `serverOrigin` in `sdk/src/transport.ts` and `frontend/electron/server.mjs`.

use url::Url;

use crate::error::{Error, Result};

/// Servers listen on 8443 unless the address names another port.
pub const DEFAULT_PORT: u16 = 8443;

/// An HTTPS origin such as `https://voice.example.com:8443`, with the port always explicit when it
/// isn't 443. It is the value signed into identity challenges.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Origin(String);

impl Origin {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn url(&self) -> Url {
        Url::parse(&self.0).expect("origins are valid URLs")
    }

    /// Host as used for SNI and certificate name checks: no brackets around IPv6 addresses.
    pub fn host(&self) -> String {
        let url = self.url();
        match url.host() {
            Some(url::Host::Ipv6(ip)) => ip.to_string(),
            Some(host) => host.to_string(),
            None => String::new(),
        }
    }

    pub fn port(&self) -> u16 {
        self.url().port_or_known_default().unwrap_or(443)
    }

    pub fn websocket_url(&self) -> String {
        format!("wss://{}/api/v1/ws", self.0.trim_start_matches("https://"))
    }
}

impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for Origin {
    type Error = Error;
    /// Accepts an already normalized origin (as stored), without applying the default port.
    fn try_from(value: String) -> Result<Self> {
        let url = Url::parse(&value).map_err(|_| Error::InvalidAddress("Not a server origin.".into()))?;
        if url.scheme() != "https" || url.origin().ascii_serialization() != value {
            return Err(Error::InvalidAddress("Not a normalized server origin.".into()));
        }
        Ok(Origin(value))
    }
}

impl From<Origin> for String {
    fn from(origin: Origin) -> String {
        origin.0
    }
}

fn has_explicit_port(source: &str) -> bool {
    let after = source.find("//").map(|i| &source[i + 2..]).unwrap_or(source);
    let authority = after.split(['/', '?', '#']).next().unwrap_or("");
    if authority.starts_with('[') {
        authority.contains("]:")
    } else {
        authority.contains(':')
    }
}

/// Parses a typed server address (`host`, `host:port`, `[v6]:port`, or an `https://` URL).
pub fn server_origin(address: &str) -> Result<Origin> {
    let invalid = || Error::InvalidAddress("Enter a server IP or host, with an optional port (default 8443).".into());
    let value = address.trim();
    let source = if value.contains("://") { value.to_owned() } else { format!("https://{value}") };
    let mut url = Url::parse(&source).map_err(|_| invalid())?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    if url.port().is_none() && !has_explicit_port(&source) {
        url.set_port(Some(DEFAULT_PORT)).map_err(|_| invalid())?;
    }
    Ok(Origin(url.origin().ascii_serialization()))
}

/// What the user typed into the connect dialog: a server address with an optional invitation,
/// shared as `server-address#invite-code`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerAddress {
    pub origin: Origin,
    pub invitation: Option<String>,
}

pub fn parse_address(input: &str) -> Result<ServerAddress> {
    let input = input.trim();
    let (address, invitation) = match input.split_once('#') {
        Some((address, code)) => {
            let code = code.trim();
            if code.is_empty() || code.len() > 256 || !code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                return Err(Error::InvalidAddress("The invitation code in that link isn't valid.".into()));
            }
            (address, Some(code.to_owned()))
        }
        None => (input, None),
    };
    Ok(ServerAddress { origin: server_origin(address)?, invitation })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_default_port() {
        assert_eq!(server_origin("voice.example.com").unwrap().as_str(), "https://voice.example.com:8443");
        assert_eq!(server_origin("127.0.0.1").unwrap().as_str(), "https://127.0.0.1:8443");
        assert_eq!(server_origin("[::1]").unwrap().as_str(), "https://[::1]:8443");
    }

    #[test]
    fn keeps_explicit_ports_including_443() {
        assert_eq!(server_origin("example.com:9000").unwrap().as_str(), "https://example.com:9000");
        // `new URL` drops :443, and so does the browser origin; the TS SDK yields the same.
        assert_eq!(server_origin("https://example.com:443").unwrap().as_str(), "https://example.com");
        assert_eq!(server_origin("[::1]:9443").unwrap().as_str(), "https://[::1]:9443");
    }

    #[test]
    fn rejects_paths_and_other_schemes() {
        assert!(server_origin("http://example.com").is_err());
        assert!(server_origin("example.com/path").is_err());
        assert!(server_origin("user@example.com").is_err());
        assert!(server_origin("").is_err());
    }

    #[test]
    fn host_strips_brackets() {
        let origin = server_origin("[::1]:9443").unwrap();
        assert_eq!(origin.host(), "::1");
        assert_eq!(origin.port(), 9443);
        assert_eq!(origin.websocket_url(), "wss://[::1]:9443/api/v1/ws");
    }

    #[test]
    fn reads_invitation_links() {
        let parsed = parse_address(" example.com:9000#abc_DEF-123 ").unwrap();
        assert_eq!(parsed.origin.as_str(), "https://example.com:9000");
        assert_eq!(parsed.invitation.as_deref(), Some("abc_DEF-123"));
        assert!(parse_address("example.com#").is_err());
        assert!(parse_address("example.com#bad code").is_err());
    }
}
