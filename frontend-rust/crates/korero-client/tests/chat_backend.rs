//! Tests the native chat transport with a real Korero backend and two signed-in connections.

mod common;

use base64::{engine::general_purpose::STANDARD, Engine};
use common::{start_session, Backend, Events};
use korero_client::chat::{ChatConnection, UploadFile};
use korero_client::{ErrorCode, Identity, SessionHandle, SessionView};
use serde_json::{json, Value};

fn chat(session: &SessionHandle, view: &SessionView, channel: &str) -> ChatConnection {
    ChatConnection::new(
        session.clone(),
        view.generation,
        view.snapshot.as_ref().unwrap().connection_id.clone(),
        channel.into(),
    )
}

async fn push(events: &mut Events, kind: &str, id: &str) {
    events.until_state(kind, 5, |events| events.events.iter().any(|(_, event)| {
        event.kind == kind && (event.payload["id"] == id || event.payload["messageId"] == id)
    })).await;
}

#[tokio::test]
#[ignore = "starts the Bun backend"]
async fn channel_chat_follows_history_and_transfers_ordered_attachments() {
    let backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let guest = backend.register(&Identity::generate(), "Chat reader").await;
    let (alice, mut alice_events) = start_session(&backend, &owner);
    let (bob, mut bob_events) = start_session(&backend, &guest);
    let alice_view = alice_events.online().await;
    let bob_view = bob_events.online().await;
    let alice_snapshot = alice_view.snapshot.as_ref().unwrap();
    let bob_snapshot = bob_view.snapshot.as_ref().unwrap();
    let channel = alice_snapshot.channels[0].id.clone();
    assert!(alice_snapshot.channel_id.is_none() && bob_snapshot.channel_id.is_none());
    assert_eq!(alice_snapshot.channel(&channel).unwrap().can_chat, Some(true));
    assert_eq!(alice_snapshot.channel(&channel).unwrap().can_attach_files, Some(true));
    assert!(alice_snapshot.message_history_cursor);
    assert!(alice_snapshot.max_attachment_bytes.unwrap() > 0);

    let writer = chat(&alice, &alice_view, &channel);
    let reader = chat(&bob, &bob_view, &channel);
    writer.follow(true).await.unwrap();
    reader.follow(true).await.unwrap();
    assert!(reader.history(None, true).await.unwrap().is_empty());

    let first = writer.send("Hello from native chat", None, None, None, vec![]).await.unwrap();
    push(&mut bob_events, "message.created", &first).await;
    let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=").unwrap();
    let other = b"second file".to_vec();
    let sent = writer.send("Two attachments", None, Some(&first), None, vec![
        UploadFile { name: "pixel.png".into(), bytes: png.clone() },
        UploadFile { name: "second.txt".into(), bytes: other.clone() },
    ]).await.unwrap();
    push(&mut bob_events, "message.created", &sent).await;

    let page = reader.history(None, true).await.unwrap();
    assert_eq!(page.len(), 2);
    assert_eq!(page[0].id, sent);
    assert_eq!(page[0].reply_to.as_ref().unwrap().id, first);
    assert_eq!(page[0].attachments[0].name, "pixel.png");
    assert_eq!(page[0].attachments[1].name, "second.txt");
    assert_eq!(reader.download(&sent, 0, page[0].attachments[0].size).await.unwrap(), png);
    assert_eq!(reader.download(&sent, 1, page[0].attachments[1].size).await.unwrap(), other);
    let older = reader.history(Some(&page[0].cursor()), true).await.unwrap();
    assert_eq!(older[0].id, first);

    writer.request::<Value>("message.edit", json!({ "messageId": sent, "text": "Updated caption" })).await.unwrap();
    push(&mut bob_events, "message.edited", &sent).await;
    writer.request::<Value>("message.pin", json!({ "channelId": channel, "messageId": sent, "pinned": true })).await.unwrap();
    push(&mut bob_events, "message.pinChanged", &sent).await;
    reader.request::<Value>("message.react", json!({ "channelId": channel, "messageId": sent, "emoji": "👍", "reacted": true })).await.unwrap();
    push(&mut alice_events, "message.reactionsChanged", &sent).await;
    let context = reader.message_context(&sent).await.unwrap();
    assert_eq!(context.last().unwrap().text, "Updated caption");
    assert!(context.last().unwrap().reactions[0].me);
    assert_eq!(reader.pins(None).await.unwrap().messages[0].id, sent);
    assert_eq!(reader.search("Updated", None).await.unwrap().messages[0].id, sent);

    writer.request::<Value>("message.delete", json!({ "messageId": sent })).await.unwrap();
    push(&mut bob_events, "message.deleted", &sent).await;
    let error = reader.download(&sent, 0, png.len() as u64).await.unwrap_err();
    assert!(error.is_code(ErrorCode::NotFound), "{error}");
    reader.follow(false).await.unwrap();

    let created: Value = alice.request_on(alice_view.generation, "channel.create", json!({ "name": "Second chat" })).await.unwrap();
    let second = created["channelId"].as_str().unwrap();
    let second_writer = chat(&alice, &alice_view, second);
    let second_reader = chat(&bob, &bob_view, second);
    second_reader.follow(true).await.unwrap();
    let unobserved = writer.send("A message in the previous channel", None, None, None, vec![]).await.unwrap();
    let observed = second_writer.send("A message in the active channel", None, None, None, vec![]).await.unwrap();
    push(&mut bob_events, "message.created", &observed).await;
    assert!(!bob_events.events.iter().any(|(_, event)| event.kind == "message.created" && event.payload["id"] == unobserved));

    alice.close().await;
    bob.close().await;
}
