//! The voice manager against a real Bun backend, with synthetic audio devices that send a tone.
//! `cargo test -p korero-voice --test backend -- --ignored`

#[path = "../../korero-client/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use futures::channel::mpsc as fmpsc;
use futures::StreamExt;
use korero_client::*;
use korero_voice::*;
use tokio::sync::watch;

struct Client {
    name: &'static str,
    session: SessionHandle,
    voice: Arc<Voice>,
    status: watch::Receiver<Option<VoiceStatus>>,
}

fn client(backend: &Backend, signed_in: &SignedIn, name: &'static str) -> Client {
    let (events, mut queue) = fmpsc::unbounded();
    let session = Session::start(backend.http(), signed_in.credentials.clone(), events);
    let (status_tx, status) = watch::channel(None);
    // Unprocessed, so noise suppression doesn't fade the steady test tone.
    let settings = VoiceSettings {
        backend: AudioBackend::Synthetic,
        audio: AudioSettings { echo_cancellation: false, noise_suppression: false, auto_gain_control: false, high_pass_filter: false },
        ..Default::default()
    };
    let voice = Arc::new(Voice::start(session.clone(), settings, move |s| {
        status_tx.send_replace(Some(s));
    }));
    let pump = voice.clone();
    tokio::spawn(async move {
        while let Some(event) = queue.next().await {
            match event {
                SessionEvent::View(view) => pump.view(&view),
                SessionEvent::Event { generation, event, .. } => pump.event(generation, &event),
                SessionEvent::Credentials(_) => {}
            }
        }
    });
    Client { name, session, voice, status }
}

impl Client {
    async fn until(&mut self, what: &str, check: impl Fn(&VoiceStatus) -> bool) {
        let name = self.name;
        let result = tokio::time::timeout(Duration::from_secs(20), self.status.wait_for(|s| s.as_ref().is_some_and(&check))).await.is_ok();
        assert!(result, "{name}: timed out waiting for {what}; status {:?}", *self.status.borrow());
    }

    async fn mode(&mut self, mode: VoiceMode) {
        self.until(&format!("{mode:?}"), |s| s.mode == mode && s.channel_id.is_some()).await;
    }

    /// Whether this client plays audio, judged over a second after letting changes settle.
    async fn hears(&self, expected: bool) {
        let mut peak = 0.0f32;
        for _ in 0..40 {
            tokio::time::sleep(Duration::from_millis(250)).await;
            self.voice.levels().await;
            tokio::time::sleep(Duration::from_millis(750)).await;
            peak = self.voice.levels().await.1;
            if (peak > 0.1) == expected && (expected || peak < 0.01) {
                return;
            }
        }
        panic!("{}: expected to hear audio: {expected}, playback peak {peak}", self.name);
    }

    async fn presence(&self, update: PresenceUpdate) {
        self.session.set_presence(update).await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "starts the Bun backend"]
async fn follows_the_session_through_permissions_and_reconnects() {
    let mut backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let member = backend.register(&Identity::generate(), "Mere").await;
    let mut alice = client(&backend, &owner, "alice");
    let mut bob = client(&backend, &member, "bob");

    // Wait for both sessions, then join the lobby.
    let lobby = loop {
        if let Ok(snapshot) = alice.session.request("state.get", serde_json::json!({})).await {
            break snapshot["channels"].as_array().unwrap().iter().find(|c| c["parentId"].is_null()).unwrap()["id"].as_str().unwrap().to_owned();
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    alice.session.join(&lobby, None).await.unwrap();
    bob.session.join(&lobby, None).await.unwrap();
    alice.mode(VoiceMode::Active).await;
    bob.mode(VoiceMode::Active).await;
    alice.until("transmitting", |s| s.transmitting).await;
    bob.hears(true).await;
    alice.hears(true).await;

    // Muting stops sending; unmuting publishes a new producer that Bob picks up from the event.
    alice.presence(PresenceUpdate { muted: Some(true), ..Default::default() }).await;
    alice.mode(VoiceMode::Muted).await;
    alice.until("not transmitting", |s| !s.transmitting).await;
    bob.hears(false).await;
    alice.presence(PresenceUpdate { muted: Some(false), ..Default::default() }).await;
    alice.mode(VoiceMode::Active).await;
    bob.hears(true).await;

    // Push-to-talk: silence until Alice holds the key, without touching the producer.
    let settings = |transmit: TransmitConfig| VoiceSettings {
        backend: AudioBackend::Synthetic,
        audio: AudioSettings { echo_cancellation: false, noise_suppression: false, auto_gain_control: false, high_pass_filter: false },
        transmit,
        ..Default::default()
    };
    alice.voice.configure(settings(TransmitConfig { mode: TransmitMode::PushToTalk, ..TransmitConfig::default() }));
    alice.until("not transmitting with the key up", |s| !s.transmitting && s.mode == VoiceMode::Active).await;
    bob.hears(false).await;
    alice.voice.set_talking(true);
    alice.until("transmitting with the key held", |s| s.transmitting).await;
    bob.hears(true).await;
    alice.voice.set_talking(false);
    alice.voice.configure(settings(TransmitConfig::default()));
    alice.until("transmitting in automatic mode", |s| s.transmitting).await;

    // Bob turns Alice down to nothing and back up.
    bob.voice.set_volume(&owner.account.id, 0.0);
    bob.hears(false).await;
    bob.voice.set_volume(&owner.account.id, 1.0);
    bob.hears(true).await;

    // Deafening stops both directions; undeafening finds Alice through media.producers.
    bob.presence(PresenceUpdate { deafened: Some(true), ..Default::default() }).await;
    bob.mode(VoiceMode::Deafened).await;
    bob.hears(false).await;
    alice.hears(false).await;
    bob.presence(PresenceUpdate { deafened: Some(false), ..Default::default() }).await;
    bob.mode(VoiceMode::Active).await;
    bob.hears(true).await;
    alice.hears(true).await;

    // A server restart drops all media; both sessions reconnect, rejoin and rebuild voice.
    backend.restart().await;
    alice.until("voice off while reconnecting", |s| s.channel_id.is_none()).await;
    alice.mode(VoiceMode::Active).await;
    bob.mode(VoiceMode::Active).await;
    bob.hears(true).await;
    alice.hears(true).await;

    // Leaving ends Alice's voice and Bob hears nothing.
    alice.session.leave().await.unwrap();
    alice.until("voice off after leaving", |s| s.channel_id.is_none()).await;
    bob.hears(false).await;

    let bob_voice = Arc::try_unwrap(bob.voice).ok();
    if let Some(voice) = bob_voice {
        voice.close().await;
    }
}
