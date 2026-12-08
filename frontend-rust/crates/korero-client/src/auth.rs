//! Identity sign-in, registration and first-owner bootstrap (`sdk/src/auth.ts`).

use serde::Serialize;

use crate::error::{Error, Result};
use crate::http::ServerHttp;
use crate::identity::Identity;
use crate::protocol::{IdentityChallenge, SignedIn};

#[derive(Clone, Debug)]
pub enum IdentityAction {
    Login { password: Option<String> },
    Register { display_name: String, invitation: Option<String>, password: Option<String> },
    Bootstrap { display_name: String, token: String, password: Option<String> },
}

impl IdentityAction {
    fn operation(&self) -> &'static str {
        match self {
            IdentityAction::Login { .. } => "login",
            IdentityAction::Register { .. } => "register",
            IdentityAction::Bootstrap { .. } => "bootstrap",
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChallengeRequest<'a> {
    operation: &'a str,
    public_key: &'a str,
    device_name: &'a str,
    origin: &'a str,
}

#[derive(Serialize)]
struct Proof {
    id: String,
    signature: String,
}

#[derive(Serialize)]
struct Login<'a> {
    id: String,
    signature: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    password: Option<&'a str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Enrollment<'a> {
    identity: Proof,
    device_name: &'a str,
    display_name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    invitation: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    token: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    password: Option<&'a str>,
}

/// Proves the identity to the server and returns the new device session.
///
/// `server_id` must come from an earlier trusted `server/info` call. The challenge is rejected
/// unless it echoes the expected server, origin, operation, key and device name.
pub async fn authenticate(http: &ServerHttp, server_id: &str, identity: &Identity, device_name: &str, action: &IdentityAction) -> Result<SignedIn> {
    let origin = http.origin().as_str();
    let operation = action.operation();
    let public_key = identity.public_key();
    let challenge: IdentityChallenge = http
        .post("/api/v1/auth/identity/challenge", &ChallengeRequest { operation, public_key: &public_key, device_name, origin }, None)
        .await?;
    if challenge.origin != origin
        || challenge.server_id != server_id
        || challenge.operation != operation
        || challenge.public_key != public_key
        || challenge.device_name != device_name
        || !challenge.binding.is_empty()
    {
        return Err(Error::Trust("The identity challenge does not match this server address or request.".into()));
    }
    let transcript = (
        "korero-identity-v1",
        server_id,
        origin,
        operation,
        &challenge.id,
        &public_key,
        "",
        device_name,
        challenge.expires_at,
    );
    let signature = identity.sign_transcript(&transcript)?;
    match action {
        IdentityAction::Login { password } => {
            http.post("/api/v1/auth/identity/login", &Login { id: challenge.id, signature, password: password.as_deref() }, None).await
        }
        IdentityAction::Register { display_name, invitation, password } => {
            let body = Enrollment {
                identity: Proof { id: challenge.id, signature },
                device_name,
                display_name,
                invitation: invitation.as_deref(),
                token: None,
                password: password.as_deref(),
            };
            http.post("/api/v1/auth/register", &body, None).await
        }
        IdentityAction::Bootstrap { display_name, token, password } => {
            let body = Enrollment {
                identity: Proof { id: challenge.id, signature },
                device_name,
                display_name,
                invitation: None,
                token: Some(token),
                password: password.as_deref(),
            };
            http.post("/api/v1/admin/bootstrap", &body, None).await
        }
    }
}
