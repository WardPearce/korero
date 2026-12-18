//! TEMPORARY: seeds a backend for checking the GPUI chat extras by hand. Delete after use.

mod common;

use std::time::Duration;

use common::*;
use korero_client::administration::EmojiKind;
use korero_client::chat::{ChatConnection, Mentions};
use korero_client::*;
use serde_json::json;

#[tokio::test]
#[ignore = "manual seeding"]
async fn seed() {
    let backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let (session, mut events) = start_session(&backend, &owner);
    let online = events.online().await;
    std::fs::write("/tmp/korero-gui-seed/server.txt", format!("{}\n{}\n", backend.origin, backend.port)).unwrap();

    let wave = std::fs::read("/tmp/korero-gui-seed/wave.png").unwrap();
    let party = std::fs::read("/tmp/korero-gui-seed/party.png").unwrap();
    let emoji = session.upload_custom_emoji(EmojiKind::Emoji, "wave", &wave).await.unwrap();
    let sticker = session.upload_custom_emoji(EmojiKind::Sticker, "party", &party).await.unwrap();

    let snapshot = online.snapshot.as_ref().unwrap();
    let channel = snapshot.channel_id.clone().unwrap_or_else(|| snapshot.channels[0].id.clone());
    let chat = ChatConnection::new(session.clone(), online.generation, snapshot.connection_id.clone(), channel.clone());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    chat.send(&format!("Meeting <t:{}:R>, at <t:{}:t> on <t:{}:D>. Code stays: `<t:0>`", now + 7200, now + 7200, now + 7200), None, None, None, Vec::new()).await.unwrap();
    let html = format!("<p>Hello <strong><span data-emoji=\"{}\">:wave:</span> everyone</strong>!</p>", emoji.id);
    let greeted = chat.send("Hello :wave: everyone!", Some(&html), None, None, Vec::new()).await.unwrap();
    session.request_on(online.generation, "message.react", json!({ "channelId": channel, "messageId": greeted, "emoji": format!("custom:{}", emoji.id), "reacted": true })).await.unwrap();
    chat.send_sticker(&sticker.id, None).await.unwrap();
    chat.send("A page: https://example.com and a video https://www.youtube.com/watch?v=dQw4w9WgXcQ", None, None, None, Vec::new()).await.unwrap();

    // Mention the first other person to come online.
    let joined = events.until("someone else online", 900, |view| view.snapshot.as_ref().is_some_and(|state| {
        state.presence.iter().any(|presence| presence.account_id != state.account.id)
    })).await;
    let state = joined.snapshot.as_ref().unwrap();
    let other = state.presence.iter().find(|presence| presence.account_id != state.account.id).unwrap();
    tokio::time::sleep(Duration::from_secs(8)).await;
    let html = format!("<p>Welcome <span data-mention=\"account:{}\">@{}</span>!</p>", other.account_id, other.display_name);
    let mentions = Mentions { accounts: vec![other.account_id.clone()], roles: Vec::new() };
    chat.send(&format!("Welcome @{}!", other.display_name), Some(&html), None, Some(&mentions), Vec::new()).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1500)).await;
}
