//! Starts a real Korero backend (`bun backend/src/index.ts`) for integration tests, like
//! `backend/tests/server.ts` does for the TypeScript suites.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use futures::channel::mpsc as fmpsc;
use futures::StreamExt;
use korero_client::*;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap()
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

pub struct Backend {
    pub origin: Origin,
    pub directory: PathBuf,
    pub port: u16,
    pub media_port: u16,
    pub setup_token: String,
    pub fingerprint: Fingerprint,
    environment: Vec<(String, String)>,
    child: Option<Child>,
}

impl Backend {
    pub async fn start(environment: &[(&str, &str)]) -> Backend {
        let directory = std::env::temp_dir().join(format!("korero-native-test-{}", rand_suffix()));
        std::fs::create_dir_all(&directory).unwrap();
        let port = free_port();
        let mut media_port = free_port();
        while media_port == port {
            media_port = free_port();
        }
        let mut backend = Backend {
            origin: server_origin(&format!("127.0.0.1:{port}")).unwrap(),
            directory,
            port,
            media_port,
            setup_token: String::new(),
            fingerprint: Fingerprint([0; 32]),
            environment: environment
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            child: None,
        };
        backend.launch().await;
        backend
    }

    async fn launch(&mut self) {
        let mut command = Command::new("bun");
        command
            .arg(repo_root().join("backend/src/index.ts"))
            .current_dir(repo_root().join("backend"))
            .env("VOICE_DATA_DIR", &self.directory)
            .env("VOICE_SERVER_HOST", "127.0.0.1")
            .env("VOICE_SERVER_PORT", self.port.to_string())
            .env("VOICE_MEDIA_PORT", self.media_port.to_string())
            .env("VOICE_MEDIA_LISTEN_IPS", r#"["127.0.0.1"]"#)
            .env("VOICE_SERVER_ORIGINS", format!(r#"["{}"]"#, self.origin))
            .env("VOICE_LIMITS_AUTH_PER_MINUTE", "200")
            .env("VOICE_LIMITS_REGISTRATION_PER_MINUTE", "100")
            .envs(self.environment.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true);
        let mut child = command.spawn().expect("bun must be installed to run backend tests");
        let stdout = child.stdout.take().unwrap();
        let (token_tx, mut token_rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            let mut previous = String::new();
            while let Ok(Some(line)) = lines.next_line().await {
                let clean = strip_ansi(&line);
                let candidate = if previous.contains("ADMIN SETUP TOKEN") {
                    Some(clean.trim().to_owned())
                } else {
                    clean
                        .split_once("First-owner setup token")
                        .and_then(|(_, rest)| rest.rsplit(": ").next())
                        .map(|t| t.trim().to_owned())
                };
                if let Some(token) = candidate
                    .filter(|t| t.len() == 43 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                {
                    let _ = token_tx.send(token);
                }
                previous = clean;
            }
        });
        self.child = Some(child);

        // Wait until TLS answers and the media worker is ready.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        let contact = loop {
            if let Ok(contact) = probe(&self.origin).await {
                let http = ServerHttp::new(
                    self.origin.clone(),
                    Trust::Pinned {
                        fingerprint: contact.fingerprint,
                    },
                )
                .unwrap();
                if http.ready().await.unwrap_or(false) {
                    break contact;
                }
            }
            assert!(tokio::time::Instant::now() < deadline, "backend did not become ready");
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        self.fingerprint = contact.fingerprint;
        if self.setup_token.is_empty() {
            self.setup_token = tokio::time::timeout(Duration::from_secs(5), token_rx.recv())
                .await
                .ok()
                .flatten()
                .unwrap_or_default();
        }
    }

    pub async fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.start_kill();
            let _ = child.wait().await;
        }
    }

    /// Restarts on the same ports and data directory, so the identity and accounts survive.
    pub async fn restart(&mut self) {
        self.stop().await;
        self.launch().await;
    }

    pub fn http(&self) -> ServerHttp {
        ServerHttp::new(
            self.origin.clone(),
            Trust::Pinned {
                fingerprint: self.fingerprint,
            },
        )
        .unwrap()
    }

    pub async fn server_id(&self) -> String {
        self.http().server_info().await.unwrap().server_id
    }

    pub async fn owner(&self, identity: &Identity) -> SignedIn {
        let action = IdentityAction::Bootstrap {
            display_name: "Owner".into(),
            token: self.setup_token.clone(),
            password: None,
        };
        authenticate(&self.http(), &self.server_id().await, identity, "Test", &action)
            .await
            .expect("bootstrap")
    }

    pub async fn register(&self, identity: &Identity, name: &str) -> SignedIn {
        let action = IdentityAction::Register {
            display_name: name.into(),
            invitation: None,
            password: None,
        };
        authenticate(&self.http(), &self.server_id().await, identity, "Test", &action)
            .await
            .expect("register")
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.start_kill();
        }
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn rand_suffix() -> String {
    format!(
        "{:x}{:x}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Session events with helpers to wait for a condition.
pub struct Events {
    receiver: fmpsc::UnboundedReceiver<SessionEvent>,
    pub view: Option<SessionView>,
    pub credentials: Vec<Credentials>,
    pub events: Vec<(u64, Event)>,
}

impl Events {
    pub fn new(receiver: fmpsc::UnboundedReceiver<SessionEvent>) -> Self {
        Events {
            receiver,
            view: None,
            credentials: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Waits until `check` holds for the latest view.
    pub async fn until(
        &mut self,
        what: &str,
        seconds: u64,
        mut check: impl FnMut(&SessionView) -> bool,
    ) -> SessionView {
        self.until_state(what, seconds, |events| events.view.as_ref().is_some_and(&mut check))
            .await;
        self.view.clone().unwrap()
    }

    /// Waits until `check` holds for everything received so far.
    pub async fn until_state(&mut self, what: &str, seconds: u64, mut check: impl FnMut(&Events) -> bool) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(seconds);
        while !check(self) {
            match tokio::time::timeout_at(deadline, self.receiver.next()).await {
                Ok(Some(SessionEvent::View(view))) => self.view = Some(view),
                Ok(Some(SessionEvent::Credentials(credentials))) => self.credentials.push(credentials),
                Ok(Some(SessionEvent::Event { generation, event, .. })) => self.events.push((generation, event)),
                Ok(None) => panic!("session ended while waiting for {what}"),
                Err(_) => panic!("timed out waiting for {what}; last view: {:?}", self.view),
            }
        }
    }

    pub async fn online(&mut self) -> SessionView {
        self.until("online", 20, |v| v.phase == Phase::Online && v.snapshot.is_some())
            .await
    }
}

pub fn start_session(backend: &Backend, signed_in: &SignedIn) -> (SessionHandle, Events) {
    let (tx, rx) = fmpsc::unbounded();
    let handle = Session::start(backend.http(), signed_in.credentials.clone(), tx);
    (handle, Events::new(rx))
}
