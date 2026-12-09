//! Integration tests against a real Bun backend. They need `bun` and the backend's dependencies:
//!
//! ```sh
//! (cd backend && bun install)
//! cargo test -p korero-client --test backend -- --ignored --test-threads 2
//! ```

mod common;

use std::time::Duration;

use common::*;
use korero_client::*;
use serde_json::json;

#[tokio::test]
#[ignore = "starts the Bun backend"]
async fn trust_probe_and_pinning() {
    let backend = Backend::start(&[]).await;
    let contact = probe(&backend.origin).await.unwrap();
    assert!(!contact.publicly_trusted, "a self-signed server must not look publicly trusted");
    let info = backend.http().server_info().await.unwrap();
    // The SPKI pin is the value the server advertises and displays to its operator.
    assert_eq!(Some(contact.fingerprint.display()), info.fingerprint);
    assert!(info.supports_current_protocol());

    // A different pin is rejected during the handshake, before any request is sent.
    let wrong = ServerHttp::new(backend.origin.clone(), Trust::Pinned { fingerprint: Fingerprint([1; 32]) }).unwrap();
    let rejected = wrong.server_info().await;
    assert!(matches!(rejected, Err(Error::Trust(_))), "{rejected:?}");
    // The platform trust store does not accept a self-signed certificate.
    let public = ServerHttp::new(backend.origin.clone(), Trust::Public).unwrap();
    assert!(matches!(public.server_info().await, Err(Error::Trust(_))));
    // The pinned certificate is valid for 127.0.0.1 but not for another name at the same address.
    let renamed = server_origin(&format!("localhost.invalid:{}", backend.port)).unwrap();
    assert!(ServerHttp::new(renamed, Trust::Pinned { fingerprint: contact.fingerprint }).unwrap().server_info().await.is_err());
    // The WebSocket uses the same decision.
    assert!(matches!(socket::Wire::connect(&backend.origin, Trust::Pinned { fingerprint: Fingerprint([2; 32]) }, 65536).await, Err(Error::Trust(_))));
}

#[tokio::test]
#[ignore = "starts the Bun backend"]
async fn bootstrap_register_login_refresh_and_logout() {
    let backend = Backend::start(&[]).await;
    let http = backend.http();
    let server_id = backend.server_id().await;
    assert!(http.server_info().await.unwrap().setup_required);

    let owner_identity = Identity::generate();
    let owner = backend.owner(&owner_identity).await;
    assert_eq!(owner.account.display_name, "Owner");
    assert!(!http.server_info().await.unwrap().setup_required);

    // Signing in again with the same key reaches the same account.
    let login = authenticate(&http, &server_id, &owner_identity, "Second device", &IdentityAction::Login { password: None }).await.unwrap();
    assert_eq!(login.account.id, owner.account.id);
    assert_ne!(login.credentials.session_id, owner.credentials.session_id);

    // A valid proof for an unknown key is NOT_FOUND.
    let stranger = Identity::generate();
    let missing = authenticate(&http, &server_id, &stranger, "Test", &IdentityAction::Login { password: None }).await.unwrap_err();
    assert!(missing.is_code(ErrorCode::NotFound), "{missing:?}");

    // The challenge is bound to the server ID the client trusts.
    let wrong_server = authenticate(&http, "00000000-0000-4000-8000-000000000000", &stranger, "Test", &IdentityAction::Login { password: None }).await;
    assert!(matches!(wrong_server, Err(Error::Trust(_))));

    let member = backend.register(&stranger, "Member").await;
    assert_ne!(member.account.id, owner.account.id);

    // Refresh rotates both tokens; the session ID stays.
    let refreshed = http.refresh(&member.credentials.refresh_token).await.unwrap();
    assert_eq!(refreshed.session_id, member.credentials.session_id);
    assert_ne!(refreshed.access_token, member.credentials.access_token);
    let sessions = http.sessions(&refreshed.access_token).await.unwrap();
    assert!(sessions.iter().any(|s| s.id == refreshed.session_id && s.current));

    let renamed = http.update_account(&refreshed.access_token, "  Renamed  ").await.unwrap();
    assert_eq!(renamed.display_name, "Renamed");
    let invalid = http.update_account(&refreshed.access_token, "").await.unwrap_err();
    assert!(invalid.is_code(ErrorCode::InvalidRequest), "{invalid:?}");

    let ticket = http.connection_ticket(&refreshed.access_token).await.unwrap();
    assert_eq!(ticket.ticket.len(), 43);

    http.logout(&refreshed.access_token).await.unwrap();
    let revoked = http.connection_ticket(&refreshed.access_token).await.unwrap_err();
    assert!(revoked.is_code(ErrorCode::AuthFailed), "{revoked:?}");
}

#[tokio::test]
#[ignore = "starts the Bun backend"]
async fn session_joins_sets_presence_and_sees_others() {
    let backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let member = backend.register(&Identity::generate(), "Mere").await;

    let (alice, mut alice_events) = start_session(&backend, &owner);
    let view = alice_events.online().await;
    let snapshot = view.snapshot.clone().unwrap();
    assert_eq!(snapshot.account.id, owner.account.id);
    assert_eq!(snapshot.channel_id, None);
    assert!(snapshot.role_name(&snapshot.account.role).is_some());
    let lobby = snapshot.channels.iter().find(|c| c.parent_id.is_none()).unwrap().id.clone();

    // A request that returns a snapshot also updates the published view.
    let joined = alice.join(&lobby, None).await.unwrap();
    assert_eq!(joined.channel_id.as_deref(), Some(lobby.as_str()));
    alice_events.until("joined view", 5, |v| v.snapshot.as_ref().is_some_and(|s| s.channel_id.as_deref() == Some(lobby.as_str()))).await;

    alice.set_presence(PresenceUpdate { muted: Some(true), ..Default::default() }).await.unwrap();

    let (bob, mut bob_events) = start_session(&backend, &member);
    bob_events.online().await;
    bob.join(&lobby, None).await.unwrap();
    // Bob sees Alice muted, and Alice's view picks up Bob through an event-driven state.get.
    let bob_view = bob_events.until("bob sees alice", 5, |v| v.snapshot.as_ref().is_some_and(|s| s.members.len() == 2)).await;
    let alice_member = bob_view.snapshot.unwrap().members.iter().find(|m| m.account_id == owner.account.id).cloned().unwrap();
    assert!(alice_member.muted && !alice_member.deafened);
    alice_events.until("alice sees bob", 5, |v| v.snapshot.as_ref().is_some_and(|s| s.members.iter().any(|m| m.account_id == member.account.id))).await;

    // Generic requests go over the same socket.
    let heartbeat = alice.request("heartbeat", json!({})).await.unwrap();
    assert!(heartbeat["time"].is_number());
    let stale = alice.request_on(view.generation + 1, "heartbeat", json!({})).await;
    assert!(matches!(stale, Err(Error::Stale(_))));
    let forbidden = bob.request("channel.delete", json!({ "channelId": lobby })).await.unwrap_err();
    assert!(forbidden.code().is_some(), "{forbidden:?}");

    let left = bob.leave().await.unwrap();
    assert_eq!(left.channel_id, None);
    alice_events.until("alice sees bob leave", 5, |v| v.snapshot.as_ref().is_some_and(|s| s.members.len() == 1)).await;

    alice.close().await;
    alice_events.until("closed", 5, |v| v.phase == Phase::Closed).await;
    bob.close().await;
}

#[tokio::test]
#[ignore = "starts the Bun backend"]
async fn reconnects_and_restores_channel_and_presence() {
    let mut backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let (session, mut events) = start_session(&backend, &owner);
    let first = events.online().await;
    let lobby = first.snapshot.unwrap().channels[0].id.clone();
    session.join(&lobby, None).await.unwrap();
    session.set_presence(PresenceUpdate { deafened: Some(true), ..Default::default() }).await.unwrap();

    backend.restart().await;
    events.until("reconnecting", 20, |v| v.phase == Phase::Reconnecting).await;
    let back = events
        .until("back online in the lobby", 40, |v| {
            v.phase == Phase::Online && v.snapshot.as_ref().is_some_and(|s| s.channel_id.as_deref() == Some(lobby.as_str()))
        })
        .await;
    assert!(back.generation > first.generation, "a new socket is a new generation");
    let me = back.snapshot.as_ref().unwrap().me().cloned().unwrap();
    assert!(me.deafened, "presence is restored after reconnecting");
    session.close().await;
}

#[tokio::test]
#[ignore = "starts the Bun backend"]
async fn refreshes_tokens_and_renews_ticket_on_the_live_socket() {
    // 20-second access tokens: the session refreshes within one maintenance tick.
    let backend = Backend::start(&[("VOICE_AUTHENTICATION_ACCESS_SECONDS", "20")]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let (session, mut events) = start_session(&backend, &owner);
    let first = events.online().await;
    events.until_state("a token refresh", 40, |e| !e.credentials.is_empty()).await;
    let refreshed = events.credentials.last().unwrap().clone();
    assert_eq!(refreshed.session_id, owner.credentials.session_id);
    // The socket survived the refresh: same generation, and requests still work.
    tokio::time::sleep(Duration::from_secs(12)).await;
    session.request("heartbeat", json!({})).await.unwrap();
    assert_eq!(events.view.as_ref().unwrap().generation, first.generation);
    assert_eq!(events.view.as_ref().unwrap().phase, Phase::Online);
    session.close().await;
}

#[tokio::test]
#[ignore = "starts the Bun backend"]
async fn revoked_device_stops_reconnecting() {
    let backend = Backend::start(&[]).await;
    let identity = Identity::generate();
    let owner = backend.owner(&identity).await;
    let (session, mut events) = start_session(&backend, &owner);
    events.online().await;
    // Revoke this device from another session of the same account.
    let other = authenticate(&backend.http(), &backend.server_id().await, &identity, "Other", &IdentityAction::Login { password: None }).await.unwrap();
    backend.http().revoke_session(&other.credentials.access_token, &owner.credentials.session_id).await.unwrap();
    let failed = events.until("failed", 10, |v| v.phase == Phase::Failed).await;
    assert_eq!(failed.failure, Some(Failure::SignInRequired));
    session.close().await;
}
