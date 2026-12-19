use std::time::Duration;

use anyhow::{ensure, Context, Result};
use gst::prelude::*;
use gst_webrtc::{WebRTCBundlePolicy, WebRTCPeerConnectionState as State, WebRTCSessionDescription};
use tokio::sync::watch;

use crate::pipeline::has;
use crate::signaling::IceServer;

pub(crate) fn require_plugins() -> Result<()> {
    ensure!(
        has("nicesrc") && has("nicesink"),
        "GStreamer's libnice ICE plugin is required for screen sharing"
    );
    for plugin in ["webrtcbin", "dtlssrtpenc", "dtlssrtpdec"] {
        ensure!(
            has(plugin),
            "GStreamer's {plugin} plugin is required for screen sharing"
        );
    }
    Ok(())
}

pub(crate) struct Peer {
    pub gst: gst::Element,
    pub state: watch::Receiver<State>,
}

impl Peer {
    pub fn new(bin: &gst::Pipeline, servers: &[IceServer]) -> Result<Self> {
        require_plugins()?;
        let element = gst::ElementFactory::make("webrtcbin")
            .property("bundle-policy", WebRTCBundlePolicy::MaxBundle)
            .property("latency", 80_u32)
            .build()
            .context("GStreamer's webrtcbin plugin is required for screen sharing")?;
        let mut stun = false;
        for server in servers {
            for url in server.urls.urls() {
                let Some((scheme, address)) = url.split_once(':') else {
                    continue;
                };
                if !matches!(scheme, "stun" | "turn" | "turns") {
                    continue;
                }
                let mut parsed = url::Url::parse(&format!(
                    "{scheme}://{}",
                    address.trim_start_matches("//").trim_end_matches('/')
                ))
                .context("Invalid ICE server address")?;
                ensure!(
                    parsed.has_host() && matches!(parsed.path(), "" | "/") && parsed.fragment().is_none(),
                    "Invalid ICE server address"
                );
                if scheme == "stun" && !stun {
                    element.set_property("stun-server", parsed.as_str());
                    stun = true;
                } else if scheme != "stun" {
                    if let Some(username) = &server.username {
                        parsed
                            .set_username(username)
                            .map_err(|()| anyhow::anyhow!("Invalid TURN username"))?;
                    }
                    if let Some(credential) = &server.credential {
                        parsed
                            .set_password(Some(credential))
                            .map_err(|()| anyhow::anyhow!("Invalid TURN credential"))?;
                    }
                    ensure!(
                        element.emit_by_name::<bool>("add-turn-server", &[&parsed.as_str()]),
                        "GStreamer rejected the TURN server"
                    );
                }
            }
        }
        let (sender, state) = watch::channel(State::New);
        element.connect_notify(Some("connection-state"), move |bin, _| {
            sender.send_replace(bin.property::<State>("connection-state"));
        });
        bin.add(&element)?;
        Ok(Self { gst: element, state })
    }

    pub async fn stats(&self) -> Option<gst::promise::PromiseReply> {
        let (promise, future) = gst::Promise::new_future();
        self.gst.emit_by_name::<()>("get-stats", &[&None::<gst::Pad>, &promise]);
        response(future).await.ok().flatten()
    }

    pub async fn offer(&self) -> Result<WebRTCSessionDescription> {
        self.description("offer", "create-offer").await
    }

    pub async fn answer(&self) -> Result<WebRTCSessionDescription> {
        self.description("answer", "create-answer").await
    }

    async fn description(&self, key: &str, signal: &str) -> Result<WebRTCSessionDescription> {
        let (promise, future) = gst::Promise::new_future();
        self.gst
            .emit_by_name::<()>(signal, &[&None::<gst::Structure>, &promise]);
        let reply = response(future)
            .await?
            .context("WebRTC did not return a session description")?;
        Ok(reply.get::<WebRTCSessionDescription>(key)?)
    }

    pub async fn local(&self, description: &WebRTCSessionDescription) -> Result<()> {
        self.set_description("set-local-description", description).await
    }

    pub async fn remote(&self, description: &WebRTCSessionDescription) -> Result<()> {
        self.set_description("set-remote-description", description).await
    }

    async fn set_description(&self, signal: &str, description: &WebRTCSessionDescription) -> Result<()> {
        let (promise, future) = gst::Promise::new_future();
        self.gst.emit_by_name::<()>(signal, &[description, &promise]);
        response(future).await?;
        Ok(())
    }
}

async fn response(future: gst::promise::PromiseFuture) -> Result<Option<gst::promise::PromiseReply>> {
    let reply = tokio::time::timeout(Duration::from_secs(8), future)
        .await
        .context("Timed out negotiating WebRTC")?
        .map_err(|error| anyhow::anyhow!("WebRTC negotiation was interrupted: {error:?}"))?;
    if let Some(reply) = &reply {
        if let Ok(error) = reply.get::<gst::glib::Error>("error") {
            return Err(error.into());
        }
    }
    Ok(reply)
}

pub(crate) async fn connected(state: &mut watch::Receiver<State>) -> Result<()> {
    let current = tokio::time::timeout(
        Duration::from_secs(20),
        state.wait_for(|state| matches!(state, State::Connected | State::Failed | State::Closed)),
    )
    .await
    .context("Timed out connecting the screen-share transport")?
    .context("The screen-share transport closed")?;
    ensure!(
        *current == State::Connected,
        "The screen-share transport could not connect"
    );
    Ok(())
}

pub(crate) async fn disconnected(state: &mut watch::Receiver<State>) -> anyhow::Error {
    loop {
        let next = state
            .wait_for(|state| matches!(state, State::Disconnected | State::Failed | State::Closed))
            .await
            .map(|state| *state);
        if !matches!(next, Ok(State::Disconnected)) {
            break;
        }
        let recovered = tokio::time::timeout(
            Duration::from_secs(15),
            state.wait_for(|state| *state != State::Disconnected),
        )
        .await;
        if recovered.is_err() {
            break;
        }
    }
    anyhow::anyhow!("The screen-share connection was lost")
}
