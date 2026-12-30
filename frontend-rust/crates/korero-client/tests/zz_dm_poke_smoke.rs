mod common;

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use common::{start_session, Backend};
use korero_client::direct::{crypto::Conversation, DirectConnection};
use korero_client::{Identity, Trust};
use serde_json::{json, Value};

async fn wait_for_archive(path: &Path, predicate: impl Fn(&[Value]) -> bool) -> bool {
    for _ in 0..50 {
        if let Some(routes) = std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice::<Vec<Value>>(&bytes).ok()) {
            if predicate(&routes) { return true }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

#[tokio::test]
#[ignore = "requires KORERO_DM_SMOKE_DIR and a built binary"]
async fn poke_appears_in_native_dm_history() {
    let backend = Backend::start(&[("VOICE_MESSAGING_PERSISTENCE", "true"), ("VOICE_AUTHENTICATION_REGISTRATION_WORK", "0")]).await;
    let (alice, bob) = (Identity::generate(), Identity::generate());
    let owner = backend.owner(&alice).await;
    let recipient = backend.register(&bob, "Bobby").await;
    let server = backend.server_id().await;
    let (sender, mut events) = start_session(&backend, &owner);
    let view = events.online().await;
    let snapshot = view.snapshot.as_ref().unwrap();
    let peer_id = &recipient.account.id;
    let directory = std::env::var("KORERO_DM_SMOKE_DIR").unwrap();
    let root = std::path::PathBuf::from(directory);
    let isolated_config = backend.directory.join("client-config");
    let config = isolated_config.join("korero-gpui").join("profiles").join("dm-smoke");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(isolated_config.join("korero-gpui/appearance.json"),
        serde_json::to_vec(&json!({ "version": 1, "active": "catppuccin-mocha" })).unwrap()).unwrap();
    let profile = json!({ "username": "Bobby", "servers": [{
        "origin": backend.origin, "serverId": server, "name": "Local test",
        "trust": Trust::Pinned { fingerprint: backend.fingerprint },
    }], "notifications": { "enabled": false } });
    std::fs::write(config.join("profile.json"), serde_json::to_vec(&profile).unwrap()).unwrap();
    let secrets = json!({
        "identity": bob.private_key(),
        format!("session:{}", backend.origin): json!({ "serverId": server, "credentials": recipient.credentials }).to_string(),
    });
    std::fs::write(config.join("secrets.json"), serde_json::to_vec(&secrets).unwrap()).unwrap();
    let archive = config.join(format!("direct-{}.json", bob.public_key()));
    let log = std::fs::File::create(root.join("app.log")).unwrap();
    let executable = common::repo_root().join("frontend-rust/target/debug/korero-gpui");
    let mut app = tokio::process::Command::new(&executable)
        .env_remove("WAYLAND_DISPLAY").env_remove("XDG_SESSION_TYPE")
        .env("XDG_CONFIG_HOME", &isolated_config).env("KORERO_GPUI_PROFILE", "dm-smoke")
        .env("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={}/unavailable", root.display()))
        .env("LD_LIBRARY_PATH", executable.parent().unwrap())
        .stderr(log).stdout(Stdio::null()).kill_on_drop(true).spawn().unwrap();
    events.until("native client online", 15, |view| view.snapshot.as_ref().is_some_and(|snapshot| {
        snapshot.presence.iter().any(|person| person.account_id == *peer_id)
    })).await;
    let rpc = DirectConnection::new(sender.clone(), view.generation, snapshot.connection_id.clone());
    let peer = rpc.peer(peer_id).await.unwrap();
    let conversation = Conversation::new(&server, &owner.account.id, alice, &peer).unwrap();
    rpc.send(&conversation.encrypt("Ordinary direct message", None).unwrap(), &[]).await.unwrap();
    assert!(wait_for_archive(&archive, |routes| routes.iter().any(|route| {
        route["messages"].as_array().is_some_and(|messages| !messages.is_empty())
    })).await, "baseline DM did not reach the native archive");
    sender.request_on(view.generation, "direct.poke", json!({ "accountId": peer_id, "message": "Check your messages" })).await.unwrap();
    assert!(wait_for_archive(&archive, |routes| routes.iter().any(|route| {
        route["pokes"].as_array().is_some_and(|pokes| pokes.iter().any(|poke| poke["message"] == "Check your messages"))
    })).await, "the accepted poke text was missing from the recipient’s DM history");
    sender.request_on(view.generation, "direct.poke", json!({ "accountId": peer_id })).await.unwrap();
    assert!(wait_for_archive(&archive, |routes| routes.iter().any(|route| {
        route["pokes"].as_array().is_some_and(|pokes| pokes.len() == 2 && pokes[1]["message"].is_null())
    })).await, "a poke without a message was missing from the recipient's DM history");
    if std::env::var_os("KORERO_DM_SMOKE_CAPTURE").is_some() {
        rpc.send(&conversation.encrypt("https://example.com", None).unwrap(), &[]).await.unwrap();
        assert!(wait_for_archive(&archive, |routes| routes.iter().any(|route| {
            route["messages"].as_array().is_some_and(|messages| messages.len() == 2)
        })).await, "the example link did not reach the client");
        let window = std::process::Command::new("xdotool").args(["search", "--onlyvisible", "--pid", &app.id().unwrap().to_string()]).output().unwrap();
        let ids = String::from_utf8(window.stdout).unwrap();
        let window = ids.lines().next().expect("native test window");
        let capture = |name: &str| {
            assert!(std::process::Command::new("import").args(["-window", window]).arg(root.join(name)).status().unwrap().success());
        };
        capture("workspace.png");
        let click = |coordinate: &str| {
            let (x, y) = coordinate.split_once(',').unwrap();
            assert!(std::process::Command::new("xdotool").args(["mousemove", "--window", window, x, y, "click", "1"]).status().unwrap().success());
        };
        if let Ok(coordinate) = std::env::var("KORERO_DM_SMOKE_CONTACT") {
            click(&coordinate);
            tokio::time::sleep(Duration::from_millis(600)).await;
            capture("conversation.png");
        }
        if let Ok(coordinate) = std::env::var("KORERO_DM_SMOKE_POKE") {
            click(&coordinate);
            tokio::time::sleep(Duration::from_millis(350)).await;
            capture("dialog.png");
        }
        if let Ok(coordinate) = std::env::var("KORERO_DM_SMOKE_PRESET") {
            click(&coordinate);
            assert!(wait_for_archive(&archive, |routes| routes.iter().any(|route| {
                route["pokes"].as_array().is_some_and(|pokes| pokes.iter().any(|poke| poke["sent"] == true && poke["message"] == "Join voice?"))
            })).await, "a poke sent from the conversation did not appear in the sender's DM history");
            events.until_state("poke received by other account", 5, |events| {
                events.events.iter().any(|(_, event)| event.kind == "direct.poked" && event.payload["message"] == "Join voice?")
            }).await;
            capture("sent.png");
            sender.close().await;
            tokio::time::sleep(Duration::from_millis(700)).await;
            capture("offline.png");
        }
    }
    app.kill().await.unwrap();
}
