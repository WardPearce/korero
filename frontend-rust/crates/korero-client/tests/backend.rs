//! Integration tests against a real Bun backend. They need `bun` and the backend's dependencies:
//!
//! ```sh
//! (cd backend && bun install)
//! cargo test -p korero-client --test backend -- --ignored --test-threads 2
//! ```

mod common;

use std::time::Duration;

use common::*;
use korero_client::administration::{
    channel_permissions_path, invitation_path, AccountPage, AuditPage, ChannelPermissions, ChannelSaved, CreatedInvitation, EmojiCatalog,
    EmojiKind, Invitation, Invitations, RoleDefinition, ServerBanner, ServerMetrics, ServerPreferences,
};
use korero_client::*;
use serde_json::json;

#[tokio::test]
#[ignore = "starts the Bun backend"]
async fn channel_settings_save_and_publish_updates() {
    let backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let (session, mut events) = start_session(&backend, &owner);
    let online = events.online().await;
    let info = session.http().server_info().await.unwrap();
    assert!(info.channel_audio_quality && info.channel_backgrounds && info.channel_icons);
    let parent = &online.snapshot.as_ref().unwrap().channels[0];

    let created: ChannelSaved = serde_json::from_value(session.request_on(online.generation, "channel.create", json!({
        "name": "Settings test", "description": "An editable channel", "parentId": parent.id,
        "capacity": 12, "password": "test-password", "icon": "🎧", "audioBitrate": 64000,
        "neededTalkPower": 5, "backgroundImageUrl": "https://example.com/channel.png"
    })).await.unwrap()).unwrap();
    let id = &created.channel_id;
    let channel = created.state.channel(id).unwrap();
    assert_eq!(channel.parent_id.as_deref(), Some(parent.id.as_str()));
    assert_eq!(channel.capacity, Some(12));
    assert_eq!(channel.audio_bitrate, Some(64_000));
    assert_eq!(channel.can_set_password, Some(true));
    assert_eq!(channel.can_manage_permissions, Some(true));
    assert!(channel.password_required);

    let path = channel_permissions_path(id);
    let table: ChannelPermissions = session.get_json(&path).await.unwrap();
    let role = table.roles.iter().find(|role| role.name == "Member").unwrap();
    let overrides = |allow| json!({ "changes": [{ "role": role.id, "permission": "speak", "allow": allow }] });
    let denied: ChannelPermissions = session.patch_json(&path, &overrides(Some(false))).await.unwrap();
    assert_eq!(denied.roles.iter().find(|item| item.id == role.id).unwrap().permissions["speak"].allow, Some(false));
    let reset: ChannelPermissions = session.patch_json(&path, &overrides(None)).await.unwrap();
    assert_eq!(reset.roles.iter().find(|item| item.id == role.id).unwrap().permissions["speak"].allow, None);

    session.request_on(online.generation, "channel.edit", json!({
        "channelId": id, "name": "Renamed", "parentId": null, "capacity": null, "password": null, "audioBitrate": null,
    })).await.unwrap();
    let updated = events.until("channel metadata invalidation", 5, |view| {
        view.snapshot.as_ref().and_then(|state| state.channel(id)).is_some_and(|channel| channel.name == "Renamed")
    }).await;
    let channel = updated.snapshot.as_ref().unwrap().channel(id).unwrap();
    assert!(channel.parent_id.is_none() && channel.capacity.is_none() && channel.audio_bitrate.is_none() && !channel.password_required);
    assert_eq!(channel.icon.as_deref(), Some("🎧"), "omitting the icon preserves it");
    assert_eq!(channel.background_image_url.as_deref(), Some("https://example.com/channel.png"));

    session.request_on(online.generation, "channel.delete", json!({ "channelId": id })).await.unwrap();
    events.until("channel deletion invalidation", 5, |view| view.snapshot.as_ref().is_some_and(|state| state.channel(id).is_none())).await;
    session.close().await;
}

#[tokio::test]
#[ignore = "starts the Bun backend"]
async fn server_settings_use_authenticated_routes_and_refresh_snapshots() {
    use base64::{engine::general_purpose::STANDARD, Engine};

    let backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let member = backend.register(&Identity::generate(), "Settings Member").await;
    let (session, mut events) = start_session(&backend, &owner);
    let online = events.online().await;
    let info = session.http().server_info().await.unwrap();
    assert!(info.extended_server_administration && info.server_administration);
    assert_eq!(info.banner_image_url, Some(None));

    let preferences: ServerPreferences = session.get_json("/api/v1/admin/preferences").await.unwrap();
    assert!(preferences.max_attachment_mi_b.is_some());
    let preferences: ServerPreferences = session.patch_json("/api/v1/admin/preferences", &json!({
        "motd": "Welcome to the test", "defaultAudioBitrate": 64000, "afkTimeoutMinutes": 11,
    })).await.unwrap();
    assert_eq!(preferences.afk_timeout_minutes, Some(11));
    assert_eq!(preferences.default_audio_bitrate, Some(64_000));
    let banner: ServerBanner = session.patch_json("/api/v1/admin/banner", &json!({ "bannerImageUrl": "https://example.com/banner.png" })).await.unwrap();
    events.until("server preferences invalidation", 5, |view| view.snapshot.as_ref().is_some_and(|state| {
        state.motd.as_deref() == Some("Welcome to the test") && state.banner_image_url == banner.banner_image_url
    })).await;

    let page: AccountPage = session.get_json("/api/v1/admin/accounts?search=Settings+Member").await.unwrap();
    assert!(page.can_define_roles);
    assert_eq!(page.accounts[0].id, member.account.id);
    let role: RoleDefinition = session.post_json("/api/v1/admin/roles", &json!({ "name": "Test listener", "permissions": ["join"], "talkPower": 10 })).await.unwrap();
    let grant = json!({ "accountId": member.account.id, "role": role.id });
    let assigned: administration::AccountRoles = session.post_json("/api/v1/admin/accounts/roles", &grant).await.unwrap();
    assert!(assigned.roles.contains(&role.id));
    let removed: administration::AccountRoles = session.delete_json("/api/v1/admin/accounts/roles", Some(&grant)).await.unwrap();
    assert!(!removed.roles.contains(&role.id));
    let _: serde_json::Value = session.delete_json("/api/v1/admin/roles/definition", Some(&json!({ "id": role.id }))).await.unwrap();

    let created: CreatedInvitation = session.post_json("/api/v1/admin/invitations", &json!({ "uses": 3 })).await.unwrap();
    let invitation: Invitation = session.patch_json(&invitation_path(&created.id), &json!({ "usesLeft": null })).await.unwrap();
    assert_eq!(invitation.uses_left, None);
    let list: Invitations = session.get_json("/api/v1/admin/invitations").await.unwrap();
    assert!(list.invitations.iter().any(|item| item.id == created.id));
    let _: serde_json::Value = session.delete_json(&invitation_path(&created.id), None).await.unwrap();

    let pixel = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=").unwrap();
    let emoji = session.upload_custom_emoji(EmojiKind::Emoji, "test_pixel", &pixel).await.unwrap();
    let catalog: EmojiCatalog = session.get_json("/api/v1/emojis").await.unwrap();
    assert!(catalog.custom_emojis.iter().any(|entry| entry.id == emoji.id));
    assert_eq!(session.custom_emoji_image(&emoji.id, emoji.size).await.unwrap(), pixel);
    session.request_on(online.generation, "emoji.rename", json!({ "id": emoji.id, "name": "new_pixel" })).await.unwrap();
    session.request_on(online.generation, "emoji.delete", json!({ "id": emoji.id })).await.unwrap();

    let metrics: ServerMetrics = session.get_json("/api/v1/admin/metrics").await.unwrap();
    assert!(metrics.connections.users >= 1);
    let audit: AuditPage = session.get_json("/api/v1/admin/audit?prefix=server").await.unwrap();
    assert!(audit.events.iter().any(|event| event.action == "server.motd_changed"));
    let forbidden = backend.http().get::<serde_json::Value>("/api/v1/admin/preferences", Some(&member.credentials.access_token)).await.unwrap_err();
    assert!(forbidden.is_code(ErrorCode::Forbidden));
    session.close().await;
}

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

#[tokio::test]
#[ignore = "starts the Bun backend"]
async fn chat_messages_keep_their_formatting() {
    use korero_client::chat::ChatConnection;

    let backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let (session, mut events) = start_session(&backend, &owner);
    let online = events.online().await;
    let snapshot = online.snapshot.as_ref().unwrap();
    let channel = snapshot.channel_id.clone().unwrap_or_else(|| snapshot.channels[0].id.clone());
    let chat = ChatConnection::new(session.clone(), online.generation, snapshot.connection_id.clone(), channel);
    chat.follow(true).await.unwrap();

    // The composer's `RichDoc::to_html` output: TipTap's shape, visible text matching `text`.
    let html = "<p>Hello <strong>bold</strong></p><ul><li><p>one</p></li></ul><pre><code>let x;\nlet y;</code></pre>";
    let id = chat.send("Hello bold\none\nlet x;\nlet y;", Some(html), None, None, Vec::new()).await.unwrap();
    let history = chat.history(None, true).await.unwrap();
    let message = history.iter().find(|message| message.id == id).unwrap();
    assert_eq!(message.html.as_deref(), Some(html), "the server keeps markup whose text matches");

    chat.edit(&id, "Hello italic", Some("<p>Hello <em>italic</em></p>"), &korero_client::chat::Mentions::default()).await.unwrap();
    let history = chat.history(None, true).await.unwrap();
    let message = history.iter().find(|message| message.id == id).unwrap();
    assert_eq!(message.text, "Hello italic");
    assert_eq!(message.html.as_deref(), Some("<p>Hello <em>italic</em></p>"));

    let plain = chat.send("no formatting", None, None, None, Vec::new()).await.unwrap();
    let history = chat.history(None, true).await.unwrap();
    assert!(history.iter().find(|message| message.id == plain).unwrap().html.is_none());
    session.close().await;
}
