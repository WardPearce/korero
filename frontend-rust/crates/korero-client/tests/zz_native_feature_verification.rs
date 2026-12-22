//! Temporary fixture for local UI verification.
mod common;

use std::{fs, path::PathBuf, time::Duration};

use common::*;
use korero_client::*;
use serde_json::{Value, json};

#[tokio::test]
#[ignore = "manual UI verification"]
async fn fixture() {
    let root = PathBuf::from(std::env::var_os("KORERO_VERIFY_DIR").unwrap());
    let mut backend = Backend::start(&[]).await;
    let id = backend.server_id().await;
    let identity = Identity::generate();
    let owner = backend.owner(&identity).await;
    let guest = backend.register(&Identity::generate(), "Test Listener").await;
    let (admin, mut events) = start_session(&backend, &owner);
    let online = events.online().await;
    let lobby = online.snapshot.unwrap().channels[0].id.clone();
    for name in ["Alpha Room", "Beta Room", "Gamma Room"] {
        admin.request_on(online.generation, "channel.create", json!({ "name": name })).await.unwrap();
    }
    admin.close().await;
    let (guest_session, mut guest_events) = start_session(&backend, &guest);
    let guest_online = guest_events.online().await;
    guest_session.join(&lobby, None).await.unwrap();

    let profile = root.join("config/korero-gpui");
    fs::create_dir_all(&profile).unwrap();
    fs::write(profile.join("profile.json"), serde_json::to_vec(&json!({
        "username": "Owner", "servers": [{ "origin": backend.origin, "serverId": id, "name": "Local verification", "trust": Trust::Pinned { fingerprint: backend.fingerprint } }],
    })).unwrap()).unwrap();
    fs::write(profile.join("secrets.json"), serde_json::to_vec(&json!({
        "identity": identity.private_key(), format!("session:{}", backend.origin): serde_json::to_string(&json!({ "serverId": id, "credentials": owner.credentials })).unwrap(),
    })).unwrap()).unwrap();
    fs::write(root.join("ready"), b"ready").unwrap();
    let mut last_picture = None;
    for _ in 0..450 {
        if root.join("done").exists() { break; }
        let view: Value = guest_session.request_on(guest_online.generation, "state.get", json!({})).await.unwrap();
        let channel_name = |channel_id: &str| view["channels"].as_array().unwrap().iter().find(|channel| channel["id"] == channel_id)
            .and_then(|channel| channel["name"].as_str()).map(str::to_owned);
        let channels: Vec<_> = view["channels"].as_array().unwrap().iter().map(|channel| json!({
            "name": channel["name"], "parent": channel["parentId"].as_str().and_then(channel_name), "position": channel["position"],
        })).collect();
        let room = view["channelId"].as_str().and_then(channel_name);
        let owner_online = view["presence"].as_array().unwrap().iter().find(|account| account["accountId"] == owner.account.id);
        let avatar = owner_online.and_then(|account| account["avatarId"].as_str()).map(str::to_owned);
        if avatar.is_some() && avatar != last_picture {
            let token = guest_session.tokens().access_token().await.unwrap();
            if let Some(png) = guest_session.http().picture(&token, &owner.account.id).await.unwrap() {
                fs::write(root.join("uploaded.png"), png).unwrap();
            }
        }
        last_picture = avatar;
        let state = json!({ "channels": channels, "guestRoom": room, "avatarUploaded": last_picture.is_some(), "visibleShares": view["screens"].as_array().map_or(0, Vec::len) });
        fs::write(root.join("state.tmp"), serde_json::to_vec_pretty(&state).unwrap()).unwrap();
        fs::rename(root.join("state.tmp"), root.join("state.json")).unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    guest_session.close().await;
    backend.stop().await;
}
