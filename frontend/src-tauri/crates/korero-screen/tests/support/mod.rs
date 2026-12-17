use std::{path::Path, process::Stdio, sync::Arc, time::Duration};

use anyhow::{ensure, Context, Result};
use futures::future::BoxFuture;
use korero_screen::{Room, RoomKey, Signaling};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::Mutex,
    time::timeout,
};

#[derive(Clone)]
pub struct Backend(Arc<Mutex<Process>>);

struct Process {
    child: Child,
    input: Option<ChildStdin>,
    output: Lines<BufReader<ChildStdout>>,
}

impl Backend {
    pub async fn start() -> Self {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/sdk-peer.ts");
        let mut child = Command::new("bun")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn().expect("Bun is required for the real backend test");
        let input = child.stdin.take();
        let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
        let ready = timeout(Duration::from_secs(35), output.next_line()).await
            .expect("Bun test backend timed out").unwrap();
        assert!(ready.is_some_and(|line| line == r#"{"value":null}"#), "Bun test backend did not start");
        Self(Arc::new(Mutex::new(Process { child, input, output })))
    }

    async fn call(&self, peer: &str, method: &str, args: Value) -> Result<Value> {
        let process = self.0.clone();
        let message = json!({ "peer": peer, "method": method, "args": args }).to_string() + "\n";
        // Keep reading the current reply even if a media pipeline is cancelled during an RPC.
        tokio::spawn(async move {
            let mut process = process.lock().await;
            process.input.as_mut().context("SDK fixture closed")?.write_all(message.as_bytes()).await?;
            let line = timeout(Duration::from_secs(15), process.output.next_line()).await??
                .context("SDK fixture stopped")?;
            let reply: Value = serde_json::from_str(&line)?;
            ensure!(reply.get("error").is_none(), "{}", reply["error"]);
            Ok(reply["value"].clone())
        }).await?
    }

    pub async fn connect(&self, peer: &'static str) -> (Session, Snapshot) {
        let snapshot: Snapshot = serde_json::from_value(self.call(peer, "connect", json!({})).await.unwrap()).unwrap();
        (Session { backend: self.clone(), peer, connection: snapshot.connection_id.clone() }, snapshot)
    }

    pub async fn stop(self) {
        let mut process = self.0.lock().await;
        process.input.take();
        let status = timeout(Duration::from_secs(10), process.child.wait()).await;
        if status.is_err() { let _ = process.child.kill().await; }
        assert!(status.unwrap().unwrap().success(), "SDK fixture exited with an error");
    }
}

#[derive(Clone)]
pub struct Session {
    backend: Backend,
    peer: &'static str,
    connection: String,
}

impl Session {
    pub async fn join(&self, channel: &str) {
        self.backend.call(self.peer, "join", json!({ "channelId": channel })).await.unwrap();
    }

    pub fn room(&self, channel: &str) -> Room {
        Room::new(Arc::new(self.clone()), RoomKey { connection_id: self.connection.clone(), channel_id: channel.to_owned() })
    }

    pub async fn until(&self, what: &str, seconds: u64, check: impl Fn(&Snapshot) -> bool) -> Snapshot {
        timeout(Duration::from_secs(seconds), async {
            loop {
                let value = self.backend.call(self.peer, "snapshot", json!({})).await.unwrap();
                let snapshot: Snapshot = serde_json::from_value(value).unwrap();
                if check(&snapshot) { return snapshot; }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        }).await.unwrap_or_else(|_| panic!("Timed out waiting for {what}"))
    }
}

impl Signaling for Session {
    fn request<'a>(&'a self, room: &'a RoomKey, kind: &'static str, payload: Value) -> BoxFuture<'a, Result<Value>> {
        Box::pin(async move {
            self.backend.call(self.peer, "signal", json!({
                "connectionId": room.connection_id, "channelId": room.channel_id, "kind": kind, "payload": payload,
            })).await
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub connection_id: String,
    pub channel_id: Option<String>,
    pub channels: Vec<Channel>,
    #[serde(default)]
    pub screens: Vec<Screen>,
}

#[derive(Deserialize)]
pub struct Channel {
    pub id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Screen {
    pub producer_id: String,
    pub audio_producer_id: Option<String>,
    #[serde(default)]
    pub viewer_count: u32,
}
