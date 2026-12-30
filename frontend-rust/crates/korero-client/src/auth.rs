//! Identity sign-in, registration and first-owner bootstrap (`sdk/src/auth.ts`).

use serde::Serialize;
use serde_json::Value;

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
    #[serde(skip_serializing_if = "Option::is_none")]
    work: Option<WorkProof>,
}

/// A solved ALTCHA challenge (`workProof` in the backend's protocol). The challenge goes back
/// exactly as the server sent it, since its signature covers every parameter.
#[derive(Clone, Debug, Serialize)]
pub struct WorkProof {
    pub challenge: Value,
    pub solution: altcha::Solution,
}

/// How long solving may take before registration gives up, as altcha-lib's default.
const WORK_TIMEOUT_MS: u64 = 90_000;

/// Solves an ALTCHA v2 challenge (PBKDF2/SHA-256 on Korero servers). CPU-bound: run it on a
/// blocking thread.
pub fn solve_work(challenge: Value) -> Result<WorkProof> {
    let parsed: altcha::Challenge =
        serde_json::from_value(challenge.clone()).map_err(|e| Error::Protocol(format!("The server sent an unreadable proof-of-work challenge: {e}")))?;
    let mut options = altcha::SolveChallengeOptions::new(&parsed);
    options.timeout_ms = WORK_TIMEOUT_MS;
    match altcha::solve_challenge(options) {
        Ok(Some(solution)) => Ok(WorkProof { challenge, solution }),
        Ok(None) => Err(Error::Protocol("Could not complete the server's proof-of-work check in time.".into())),
        Err(error) => Err(Error::Protocol(format!("Could not solve the server's proof-of-work check: {error}"))),
    }
}

#[derive(serde::Deserialize)]
struct WorkResponse {
    challenge: Option<Value>,
}

/// Progress of the registration proof-of-work, as the SDK's `onWork`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkState {
    Solving,
    Solved,
}

/// Fetches and solves the proof-of-work a server asks for before registering
/// (`registrationWork` in `sdk/src/auth.ts`). `None` when the server needs none, including
/// servers from before the requirement existed (404).
pub async fn registration_work(http: &ServerHttp, on_work: &(dyn Fn(WorkState) + Send + Sync)) -> Result<Option<WorkProof>> {
    let response: WorkResponse = match http.post("/api/v1/auth/work", &serde_json::json!({}), None).await {
        Ok(response) => response,
        Err(Error::Server { status: Some(404), .. }) => return Ok(None),
        Err(error) => return Err(error),
    };
    let Some(challenge) = response.challenge.filter(|c| !c.is_null()) else { return Ok(None) };
    on_work(WorkState::Solving);
    let proof = tokio::task::spawn_blocking(move || solve_work(challenge)).await.map_err(|e| Error::Protocol(e.to_string()))??;
    on_work(WorkState::Solved);
    Ok(Some(proof))
}

/// Proves the identity to the server and returns the new device session.
///
/// `server_id` must come from an earlier trusted `server/info` call. The challenge is rejected
/// unless it echoes the expected server, origin, operation, key and device name.
pub async fn authenticate(http: &ServerHttp, server_id: &str, identity: &Identity, device_name: &str, action: &IdentityAction) -> Result<SignedIn> {
    authenticate_with_progress(http, server_id, identity, device_name, action, &|_| {}).await
}

/// [`authenticate`], reporting while registration solves the server's proof-of-work challenge,
/// which can take several seconds.
pub async fn authenticate_with_progress(
    http: &ServerHttp,
    server_id: &str,
    identity: &Identity,
    device_name: &str,
    action: &IdentityAction,
    on_work: &(dyn Fn(WorkState) + Send + Sync),
) -> Result<SignedIn> {
    let origin = http.origin().as_str();
    let operation = action.operation();
    // Solved before the identity challenge is issued, so slow devices don't run out its short
    // lifetime.
    let work = match action {
        IdentityAction::Register { .. } => registration_work(http, on_work).await?,
        _ => None,
    };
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
                work,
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
                work: None,
            };
            http.post("/api/v1/admin/bootstrap", &body, None).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A challenge made by the backend's `RegistrationWork` (altcha-lib 2.10, PBKDF2/SHA-256,
    /// cost 5000) with a small counter, so solving is quick.
    fn backend_challenge() -> Value {
        let options = altcha::CreateChallengeOptions {
            algorithm: "PBKDF2/SHA-256".into(),
            cost: 5_000,
            counter: Some(7),
            hmac_signature_secret: Some("signature-secret".into()),
            ..Default::default()
        };
        serde_json::to_value(altcha::create_challenge(options).unwrap()).unwrap()
    }

    #[test]
    fn solves_and_verifies_a_pbkdf2_challenge() {
        let challenge = backend_challenge();
        let proof = solve_work(challenge.clone()).unwrap();
        assert_eq!(proof.challenge, challenge, "the challenge is returned untouched");
        assert_eq!(proof.solution.counter, 7);
        let parsed: altcha::Challenge = serde_json::from_value(challenge).unwrap();
        let verified = altcha::verify_solution(altcha::VerifySolutionOptions::new(&parsed, &proof.solution, "signature-secret")).unwrap();
        assert!(verified.verified && !verified.expired);
        let body = serde_json::to_value(&proof).unwrap();
        assert!(body["solution"]["derivedKey"].is_string(), "{body}");
    }

    #[test]
    fn rejects_a_malformed_challenge() {
        assert!(solve_work(serde_json::json!({ "parameters": { "algorithm": "PBKDF2/SHA-256" } })).is_err());
    }
}
