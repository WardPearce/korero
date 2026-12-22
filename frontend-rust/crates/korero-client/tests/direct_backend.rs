//! WebSocket and HTTP interoperability with the real Korero server.

mod common;

use common::{start_session, Backend, Events};
use korero_client::direct::crypto::{contact_nonce, encrypt_attachment, ContactProofContext, Conversation, DirectContent};
use korero_client::direct::{ContactProof, DirectConnection, DirectMessage};
use korero_client::{ErrorCode, Identity, SessionHandle, SessionView};
use serde::de::DeserializeOwned;

fn direct(session: &SessionHandle, view: &SessionView) -> DirectConnection {
    DirectConnection::new(session.clone(), view.generation, view.snapshot.as_ref().unwrap().connection_id.clone())
}

async fn push<T: DeserializeOwned>(events: &mut Events, kind: &str, key: &str, value: &str) -> T {
    events.until_state(kind, 10, |events| {
        events.events.iter().any(|(_, event)| event.kind == kind && event.payload[key] == value)
    }).await;
    let index = events.events.iter().position(|(_, event)| event.kind == kind && event.payload[key] == value).unwrap();
    serde_json::from_value(events.events.remove(index).1.payload).unwrap()
}

#[tokio::test]
#[ignore = "starts the Bun backend"]
async fn direct_messages_prove_identity_transfer_files_and_survive_offline_delivery() {
    let backend = Backend::start(&[("VOICE_MESSAGING_PERSISTENCE", "true")]).await;
    let (alice, bob) = (Identity::generate(), Identity::generate());
    let owner = backend.owner(&alice).await;
    let recipient = backend.register(&bob, "Bob").await;
    let (sender, mut sender_events) = start_session(&backend, &owner);
    let (receiver, mut receiver_events) = start_session(&backend, &recipient);
    let sender_view = sender_events.online().await;
    let receiver_view = receiver_events.online().await;
    let sender_id = &sender_view.snapshot.as_ref().unwrap().account.id;
    let receiver_id = &receiver_view.snapshot.as_ref().unwrap().account.id;
    let sender_rpc = direct(&sender, &sender_view);
    let receiver_rpc = direct(&receiver, &receiver_view);
    let peer = sender_rpc.peer(receiver_id).await.unwrap();
    let sender_peer = receiver_rpc.peer(sender_id).await.unwrap();
    let server_id = backend.server_id().await;
    let outgoing = Conversation::new(&server_id, sender_id, alice, &peer).unwrap();
    let incoming = Conversation::new(&server_id, receiver_id, bob.clone(), &sender_peer).unwrap();
    assert_eq!(outgoing.safety_code(), incoming.safety_code());

    let origin = backend.origin.to_string();
    let nonce = contact_nonce();
    let context = ContactProofContext {
        origin: &origin, server_id: &server_id, requester_id: sender_id, holder_id: receiver_id, nonce: &nonce,
    };
    sender_rpc.challenge(receiver_id, &nonce).await.unwrap();
    let challenge: ContactProof = push(&mut receiver_events, "direct.contactProof", "nonce", &nonce).await;
    assert_eq!(challenge.account_id, *sender_id);
    receiver_rpc.prove(&nonce, &context.sign(&bob).unwrap()).await.unwrap();
    let proof: ContactProof = push(&mut sender_events, "direct.contactProof", "nonce", &nonce).await;
    assert_eq!(proof.account_id, *receiver_id);
    assert!(context.verify(&peer.public_key, &proof.signature.unwrap()));

    let (file, bytes) = encrypt_attachment("hello.txt", b"encrypted file").unwrap();
    let mut content = DirectContent {
        text: "Kia ora".into(), html: Some("<p><strong>Kia ora</strong></p>".into()), sticker_id: None, attachments: vec![file],
    };
    let packet = outgoing.encrypt(&content.encode().unwrap(), None).unwrap();
    assert!(!sender_rpc.send(&packet, &[bytes]).await.unwrap().queued);
    let message: DirectMessage = push(&mut receiver_events, "direct.created", "id", &packet.id).await;
    let opened = DirectContent::decode(incoming.decrypt(&message).unwrap());
    assert_eq!(opened.text, content.text);
    assert_eq!(receiver_rpc.download(&packet.id, 0, &opened.attachments[0]).await.unwrap(), b"encrypted file");
    content.text = "Edited".into();
    let edit = outgoing.encrypt(&content.encode().unwrap(), Some(&packet.id)).unwrap();
    sender_rpc.edit(&edit).await.unwrap();
    let message: DirectMessage = push(&mut receiver_events, "direct.edited", "id", &packet.id).await;
    assert_eq!(DirectContent::decode(incoming.decrypt(&message).unwrap()).text, "Edited");
    assert_eq!(receiver_rpc.inbox().await.unwrap()[0].account_id, *sender_id);
    assert_eq!(receiver_rpc.history(sender_id, None).await.unwrap().messages[0].reference.id, packet.id);
    sender_rpc.delete(receiver_id, &packet.id).await.unwrap();
    let _: serde_json::Value = push(&mut receiver_events, "direct.deleted", "id", &packet.id).await;

    receiver_rpc.block(sender_id, true).await.unwrap();
    let queued = outgoing.encrypt("Sent while offline", None).unwrap();
    assert!(sender_rpc.send(&queued, &[]).await.unwrap_err().is_code(ErrorCode::Forbidden));
    receiver_rpc.block(sender_id, false).await.unwrap();
    receiver.close().await;
    sender_events.until("recipient offline", 10, |view| view.snapshot.as_ref().is_some_and(|snapshot| {
        !snapshot.presence.iter().any(|presence| &presence.account_id == receiver_id)
    })).await;
    assert!(sender_rpc.send(&queued, &[]).await.unwrap().queued);

    let (receiver, mut events) = start_session(&backend, &recipient);
    let receiver_rpc = direct(&receiver, &events.online().await);
    let messages = receiver_rpc.pending().await.unwrap();
    assert_eq!(incoming.decrypt(&messages[0]).unwrap(), "Sent while offline");
    receiver_rpc.acknowledge(&[messages[0].reference.id.clone()]).await.unwrap();
    assert!(receiver_rpc.pending().await.unwrap().is_empty());
    sender.close().await;
    receiver.close().await;
}
