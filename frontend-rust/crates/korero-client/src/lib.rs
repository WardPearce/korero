//! A native client for the Korero protocol, independent of any UI toolkit.
//!
//! - [`trust`]: certificate probing and pinning (`docs/server-identity.md`)
//! - [`identity`] and [`auth`]: Ed25519 identities and signed challenges (`docs/authentication.md`)
//! - [`http`] and [`socket`]: HTTPS requests and the WebSocket envelope (`docs/protocol.md`)
//! - [`session`]: the reconnecting signalling session the application runs per server

pub mod administration;
pub mod auth;
pub mod chat;
pub mod direct;
pub mod device_link;
pub mod error;
pub mod hosted;
pub mod http;
pub mod identity;
pub mod origin;
pub mod protocol;
pub mod session;
pub mod socket;
pub mod trust;

pub use auth::{authenticate, authenticate_with_progress, IdentityAction, WorkState};
pub use error::{Error, ErrorCode, Result};
pub use http::ServerHttp;
pub use identity::Identity;
pub use origin::{parse_address, server_origin, Origin, ServerAddress};
pub use protocol::*;
pub use session::{Failure, Phase, Session, SessionEvent, SessionHandle, SessionView};
pub use trust::{probe, CertificateContact, Fingerprint, Trust};
