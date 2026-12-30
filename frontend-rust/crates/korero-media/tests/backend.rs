//! Voice against a real Bun backend: one client sends a synthetic tone through the server and
//! another receives and decodes it. Run with
//! `cargo test -p korero-media --test backend -- --ignored`.

#[path = "../../korero-client/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;

use std::time::Duration;

use common::*;
use korero_client::*;
use korero_media::*;
use serde_json::{json, Value};

/// Answers the engine's signals over `session`, as the voice manager does.
fn signalling(session: SessionHandle) -> impl Fn(Signal) + Send + Sync + 'static {
    let runtime = tokio::runtime::Handle::current();
    move |signal| {
        let session = session.clone();
        match signal {
            Signal::Connect { transport_id, dtls_parameters, reply } => {
                runtime.spawn(async move {
                    let payload = json!({ "transportId": transport_id, "dtlsParameters": dtls_parameters });
                    let result = session.request("media.transport.connect", payload.clone()).await;
                    if let Err(error) = &result {
                        eprintln!("media.transport.connect failed: {error} for {payload}");
                    }
                    reply.send(result.map(|_| ()).map_err(|e| e.to_string()));
                });
            }
            Signal::Produce { transport_id, kind, rtp_parameters, reply } => {
                runtime.spawn(async move {
                    let payload = json!({ "transportId": transport_id, "kind": kind, "rtpParameters": rtp_parameters });
                    let result = session.request("media.producer.create", payload.clone()).await;
                    if let Err(error) = &result {
                        eprintln!("media.producer.create failed: {error} for {payload}");
                    }
                    reply.send(result.map_err(|e| e.to_string()).and_then(|v| v["id"].as_str().map(str::to_owned).ok_or_else(|| "no producer id".to_owned())));
                });
            }
            Signal::ConnectionState { .. } => {}
        }
    }
}

/// Playback peak after the audio path has had time to settle.
async fn peak_after(engine: &MediaEngine) -> f32 {
    tokio::time::sleep(Duration::from_millis(1500)).await;
    engine.take_levels().await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    engine.take_levels().await.unwrap().1
}

fn inbound_bytes(stats: &Value) -> u64 {
    stats.as_array().into_iter().flatten().filter(|s| s["type"] == "inbound-rtp").filter_map(|s| s["bytesReceived"].as_u64()).sum()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "starts the Bun backend"]
async fn sends_a_tone_through_the_server_and_plays_it() {
    let backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let member = backend.register(&Identity::generate(), "Mere").await;
    let (alice, mut alice_events) = start_session(&backend, &owner);
    let lobby = alice_events.online().await.snapshot.unwrap().channels.iter().find(|c| c.parent_id.is_none()).unwrap().id.clone();
    alice.join(&lobby, None).await.unwrap();
    let (bob, mut bob_events) = start_session(&backend, &member);
    bob_events.online().await;
    bob.join(&lobby, None).await.unwrap();

    let sender = MediaEngine::start(AudioBackend::Synthetic, signalling(alice.clone())).unwrap();
    let receiver = MediaEngine::start(AudioBackend::Synthetic, signalling(bob.clone())).unwrap();

    // Alice sends.
    let capabilities = alice.request("media.capabilities", json!({})).await.unwrap();
    sender.load(&capabilities).await.unwrap();
    assert!(sender.can_produce_audio().await.unwrap());
    let send_options = alice.request("media.transport.create", json!({ "direction": "send" })).await.unwrap();
    sender.create_transport(Direction::Send, &send_options).await.unwrap();
    // Noise suppression would treat the steady tone as noise; send it unprocessed.
    let raw = AudioSettings { echo_cancellation: false, noise_suppression: false, auto_gain_control: false, high_pass_filter: false };
    let producer_id = sender.produce_audio(raw, 64_000).await.unwrap();

    // Bob receives, as a late joiner: list producers, consume, resume.
    let receive_capabilities = receiver.load(&bob.request("media.capabilities", json!({})).await.unwrap()).await.unwrap();
    let receive_options = bob.request("media.transport.create", json!({ "direction": "receive" })).await.unwrap();
    receiver.create_transport(Direction::Receive, &receive_options).await.unwrap();
    let producers = bob.request("media.producers", json!({})).await.unwrap();
    assert!(producers.as_array().unwrap().iter().any(|p| p["producerId"] == producer_id.as_str()), "{producers}");
    let consumer = bob
        .request("media.consumer.create", json!({ "transportId": receive_options["id"], "producerId": producer_id, "rtpCapabilities": receive_capabilities }))
        .await
        .unwrap();
    receiver.consume(&consumer, 1.0).await.unwrap();
    bob.request("media.consumer.resume", json!({ "consumerId": consumer["id"] })).await.unwrap();

    // The tone (peak 0.3) comes out of Bob's playback.
    let mut heard = 0.0f32;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        heard = heard.max(receiver.take_levels().await.unwrap().1);
        if heard > 0.2 {
            break;
        }
    }
    assert!(heard > 0.2, "playback peak {heard}");
    let received = inbound_bytes(&receiver.consumer_stats(&producer_id).await.unwrap());
    assert!(received > 1000, "received {received} bytes");
    let server_stats = alice.request("media.transport.stats", json!({ "transportId": send_options["id"] })).await.unwrap();
    assert!(server_stats.as_array().unwrap().iter().any(|s| s["bytesReceived"].as_u64().unwrap_or(0) > 1000), "{server_stats}");
    let (sent_level, _) = sender.take_levels().await.unwrap();
    assert!(sent_level > 0.2, "microphone peak {sent_level}");

    let state = sender.take_transmit_state().await.unwrap();
    assert!(state.speaking && state.open, "{state:?}");

    // Push-to-talk sends silence until the key is held, through WebRTC's audio processing.
    sender.set_transmit_config(TransmitConfig { mode: TransmitMode::PushToTalk, ..TransmitConfig::open() }).await.unwrap();
    let released = peak_after(&receiver).await;
    assert!(released < 0.01, "playback peak with the talk key up {released}");
    assert!(!sender.take_transmit_state().await.unwrap().speaking);
    sender.set_talking(true).await.unwrap();
    let held = peak_after(&receiver).await;
    assert!(held > 0.2, "playback peak with the talk key held {held}");
    sender.set_transmit_config(TransmitConfig::open()).await.unwrap();

    // Gating the microphone silences Bob's playback without renegotiating.
    sender.set_sending(false).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    receiver.take_levels().await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (_, gated) = receiver.take_levels().await.unwrap();
    assert!(gated < 0.01, "playback peak while gated {gated}");

    // Closing on both ends.
    sender.close_transport(Direction::Send).await.unwrap();
    // The local close sends a DTLS close alert, after which the server may already have dropped it.
    match alice.request("media.transport.close", json!({ "transportId": send_options["id"] })).await {
        Ok(_) => {}
        Err(error) => assert_eq!(error.code(), Some(&ErrorCode::NotFound), "{error:?}"),
    }
    drop(sender);
    drop(receiver);
}
