//! TEMPORARY: seeds a backend for checking the GPUI image viewer by hand. Delete after use.

mod common;

use std::time::Duration;

use common::*;
use korero_client::chat::{ChatConnection, UploadFile};
use korero_client::*;

#[tokio::test]
#[ignore = "manual seeding"]
async fn seed() {
    let backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let (session, mut events) = start_session(&backend, &owner);
    let online = events.online().await;
    std::fs::write("/tmp/korero-gui-seed/server.txt", format!("{}\n{}\n", backend.origin, backend.port)).unwrap();
    let snapshot = online.snapshot.as_ref().unwrap();
    let channel = snapshot.channel_id.clone().unwrap_or_else(|| snapshot.channels[0].id.clone());
    let chat = ChatConnection::new(session.clone(), online.generation, snapshot.connection_id.clone(), channel.clone());
    let file = |name: &str| UploadFile { name: name.into(), bytes: std::fs::read(format!("/tmp/korero-gui-seed/{name}")).unwrap() };
    chat.send("One image", None, None, None, vec![file("solo.png")]).await.unwrap();
    chat.send("Three images", None, None, None, vec![file("one.jpg"), file("two.jpg"), file("three.jpg")]).await.unwrap();
    chat.send("Two images", None, None, None, vec![file("two.jpg"), file("three.jpg")]).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1800)).await;
}
