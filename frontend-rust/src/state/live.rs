//! `KoreroApp` methods that drive live servers: the connect flow (`connect-flow.svelte.ts`),
//! sessions, and the actions behind the channel pane and voice toolbar.
//!
//! Every network call runs on the networking runtime through [`run`]. Results come back to the
//! entity with `this.update`, which also re-renders. The UI never changes voice state by itself:
//! toggles send a request and wait for the server's snapshot.

use crate::i18n::{t, t_with};
use std::collections::HashSet;

use futures::{FutureExt, StreamExt};
use gpui::{Context, SharedString};
use korero_client::hosted::BookmarkPassword;
use korero_client::{
    authenticate, authenticate_with_progress, parse_address, probe, Error, ErrorCode, IdentityAction, Origin, Phase, PresenceUpdate, Registration, Session, SessionEvent, ServerHttp, Trust, WorkState,
};

use super::runtime::{run, runtime};
use super::direct::{Address, LoggedPoke, PokeRef};
use super::notifications::{events::{self, Incoming}, preferences::Sound};
use super::voice::{Voice, VoiceMode, VoiceSettings, VoiceStatus};
use super::hosted::ProfileEdit;
use super::store::{KnownServer, SavedServer, StoredSession};
use super::{channels_from_snapshot, ConnectFlow, ConnectStep, Discovery, LiveServer, DEVICE_NAME};
use crate::app::{KoreroApp, Modal, RoomView, TextField};

/// What an identity request produced, for deciding the next step.
enum SignInOutcome {
    Done(korero_client::SignedIn, Option<String>),
    /// The server needs more from the user; the connect dialog shows the access step.
    NeedsAccess(Option<String>),
    WrongPassword(Option<String>),
}

impl KoreroApp {
    fn live_mut(&mut self) -> &mut super::Live {
        self.live.as_mut().expect("live mode")
    }

    pub fn field_text(&self, field: TextField) -> String {
        self.form.get(&field).cloned().unwrap_or_default()
    }

    pub fn set_field(&mut self, field: TextField, value: impl Into<String>) {
        self.form.insert(field, value.into());
    }

    // ---------------------------------------------------------------------------------------
    // Connect flow
    // ---------------------------------------------------------------------------------------

    pub fn open_connect(&mut self, address: Option<String>, cx: &mut Context<Self>) {
        if let Some(live) = self.live.as_mut() {
            live.connect = ConnectFlow::default();
            if !live.identity_ready() {
                return self.prompt_identity(cx);
            }
        }
        for field in [TextField::SetupToken, TextField::ServerPassword, TextField::InvitationCode] {
            self.form.remove(&field);
        }
        if let Some(address) = address {
            self.set_field(TextField::ServerAddress, address);
        }
        self.active_field = Some(TextField::ServerAddress);
        self.open_modal(Modal::Connect, cx);
    }

    fn connect_failed(&mut self, error: impl ToString, cx: &mut Context<Self>) {
        let connect = &mut self.live_mut().connect;
        connect.busy = false;
        connect.error = Some(error.to_string());
        cx.notify();
    }

    /// Step 1: find the server and check its certificate.
    pub fn connect_submit_address(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut() else { return };
        if live.connect.busy {
            return;
        }
        let address = match parse_address(&self.form.get(&TextField::ServerAddress).cloned().unwrap_or_default()) {
            Ok(address) => address,
            Err(error) => return self.connect_failed(error, cx),
        };
        let live = self.live_mut();
        if let Some(index) = live.index_of(&address.origin).filter(|&i| live.servers[i].active()) {
            // Already connected: show it.
            self.modal = None;
            self.focus_server(index, cx);
            return;
        }
        if let Some(code) = &address.invitation {
            self.set_field(TextField::InvitationCode, code.clone());
        }
        let live = self.live_mut();
        live.connect.busy = true;
        live.connect.error = None;
        let previous = live.profile.known_servers.get(&address.origin).map(|server| server.trust)
            .or_else(|| live.index_of(&address.origin).map(|i| live.servers[i].saved.trust));
        cx.notify();
        let origin = address.origin.clone();
        cx.spawn(async move |this, cx| {
            let contact = run(async move { probe(&origin).await }).await;
            let _ = this.update(cx, |app, cx| match contact {
                Err(error) => app.connect_failed(error, cx),
                Ok(contact) => {
                    let previous_pin = match previous {
                        Some(Trust::Pinned { fingerprint }) => Some(fingerprint),
                        _ => None,
                    };
                    if previous_pin == Some(contact.fingerprint) {
                        app.load_server(contact.origin, Trust::Pinned { fingerprint: contact.fingerprint }, cx);
                    } else if contact.publicly_trusted && previous_pin.is_none() {
                        app.load_server(contact.origin, Trust::Public, cx);
                    } else {
                        let connect = &mut app.live_mut().connect;
                        connect.busy = false;
                        connect.step = ConnectStep::Trust { contact, previous: previous_pin };
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Step 2: the user compared the fingerprint and approved it.
    pub fn connect_approve_trust(&mut self, cx: &mut Context<Self>) {
        let connect = &mut self.live_mut().connect;
        let ConnectStep::Trust { contact, .. } = std::mem::replace(&mut connect.step, ConnectStep::Address) else { return };
        connect.busy = true;
        cx.notify();
        self.load_server(contact.origin, Trust::Pinned { fingerprint: contact.fingerprint }, cx);
    }

    pub fn connect_back(&mut self, cx: &mut Context<Self>) {
        let connect = &mut self.live_mut().connect;
        connect.step = ConnectStep::Address;
        connect.discovery = None;
        connect.error = None;
        connect.busy = false;
        cx.notify();
    }

    /// Reads server info over the trusted connection, then signs in or asks for access details.
    fn load_server(&mut self, origin: Origin, trust: Trust, cx: &mut Context<Self>) {
        self.live_mut().connect.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = run(async move {
                let http = ServerHttp::new(origin, trust)?;
                let info = http.server_info().await?;
                if !info.supports_current_protocol() {
                    return Err(Error::ServerOutdated);
                }
                Ok(Discovery { http, info })
            })
            .await;
            let _ = this.update(cx, |app, cx| match result {
                Err(error) => app.connect_failed(error, cx),
                Ok(discovery) => {
                    let live = app.live_mut();
                    // A different server ID at a known address is a different server: its old
                    // credentials must not be offered to it.
                    if let Some(index) = live.index_of(discovery.http.origin()) {
                        if live.servers[index].saved.server_id != discovery.info.server_id {
                            live.forget_server_session(discovery.http.origin());
                        }
                    }
                    live.connect.discovery = Some(discovery.clone());
                    live.connect.busy = false;
                    if discovery.info.setup_required {
                        live.connect.step = ConnectStep::Access;
                        cx.notify();
                    } else {
                        app.connect_sign_in(cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Step 3: submitting the access form, or continuing after discovery.
    pub fn connect_sign_in(&mut self, cx: &mut Context<Self>) {
        let token = self.field_text(TextField::SetupToken).trim().to_owned();
        let entered = Some(self.field_text(TextField::ServerPassword)).filter(|p| !p.is_empty());
        let invitation = Some(self.field_text(TextField::InvitationCode).trim().to_owned()).filter(|c| !c.is_empty());
        let Some(live) = self.live.as_mut().filter(|live| !live.connect.busy) else { return };
        let Some(discovery) = live.connect.discovery.clone() else { return };
        let Some(identity) = live.identity.clone() else { return };
        let username = live.username().to_owned();
        let password = entered.or_else(|| live.bookmark_password(discovery.http.origin(), &discovery.info.server_id));
        live.connect.busy = true;
        live.connect.error = None;
        let prompted = matches!(live.connect.step, ConnectStep::Access);
        cx.notify();
        let (work_tx, mut work_rx) = futures::channel::mpsc::unbounded();
        cx.spawn(async move |this, cx| {
            // Ends once sign-in drops the sender.
            while let Some(state) = work_rx.next().await {
                let _ = this.update(cx, |app, cx| {
                    let connect = &mut app.live_mut().connect;
                    connect.verifying = connect.busy && state == WorkState::Solving;
                    cx.notify();
                });
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let outcome = run(async move {
                let on_work = move |state| {
                    let _ = work_tx.unbounded_send(state);
                };
                sign_in(&discovery, &identity, &username, &token, password, invitation, prompted, &on_work).await
            })
            .await;
            let _ = this.update(cx, |app, cx| {
                app.live_mut().connect.verifying = false;
                app.connect_sign_in_done(outcome, cx);
            });
        })
        .detach();
    }

    fn connect_sign_in_done(&mut self, outcome: Result<SignInOutcome, Error>, cx: &mut Context<Self>) {
        match outcome {
            Err(error) => self.connect_failed(error, cx),
            Ok(SignInOutcome::NeedsAccess(message)) => {
                let invitation_required = self.live_mut().connect.discovery.as_ref()
                    .is_some_and(|discovery| discovery.info.registration != Registration::Open);
                self.connect_needs_access(message, invitation_required, cx);
            }
            Ok(SignInOutcome::WrongPassword(password)) => {
                if let Some(password) = &password {
                    self.forget_rejected_bookmark_password(password, cx);
                }
                let message = if password.is_none() { t("app.enterPassword") } else { t("native.state.live.thatServerPasswordIsntRight") };
                self.connect_needs_access(Some(message.into()), false, cx);
            }
            Ok(SignInOutcome::Done(signed_in, password)) => self.connect_finished(signed_in, password, cx),
        }
    }

    fn connect_needs_access(&mut self, message: Option<String>, invitation_required: bool, cx: &mut Context<Self>) {
        let connect = &mut self.live_mut().connect;
        connect.busy = false;
        connect.error = message;
        connect.step = ConnectStep::Access;
        connect.invitation_required = invitation_required;
        cx.notify();
    }

    fn forget_rejected_bookmark_password(&mut self, password: &str, cx: &mut Context<Self>) {
        let live = self.live_mut();
        let Some(discovery) = &live.connect.discovery else { return };
        let origin = discovery.http.origin().clone();
        let server_id = discovery.info.server_id.clone();
        if live.bookmark_password(&origin, &server_id).as_deref() != Some(password) {
            return;
        }
        if live.hosted.is_some() {
            self.edit_hosted_profile(ProfileEdit::ForgetPassword(BookmarkPassword { origin, server_id, password: password.into() }), cx);
        } else {
            live.store.forget_bookmark_password(&origin);
        }
    }

    fn connect_finished(&mut self, signed_in: korero_client::SignedIn, password: Option<String>, cx: &mut Context<Self>) {
        let live = self.live_mut();
        let Some(discovery) = live.connect.discovery.take() else { return };
        let origin = discovery.http.origin().clone();
        let saved = SavedServer {
            origin: origin.clone(),
            server_id: discovery.info.server_id.clone(),
            name: discovery.info.name.clone(),
            trust: discovery.http.trust(),
            password_required: discovery.info.password_required,
            auto_connect: live.index_of(&origin).map_or(true, |index| live.servers[index].saved.auto_connect),
        };
        let previous = live.index_of(&origin);
        let remember = live.connect.remember || previous.is_some_and(|index| live.servers[index].remembered);
        let hosted = live.hosted.is_some();
        let stored = StoredSession { server_id: saved.server_id.clone(), credentials: signed_in.credentials.clone() };
        let mut problems = Vec::new();
        if remember {
            if let Err(error) = live.save_server_session(&origin, &stored) {
                problems.push(error);
            }
            live.profile.known_servers.insert(origin.clone(), KnownServer { server_id: saved.server_id.clone(), trust: saved.trust });
        }
        let password = password.map(|password| BookmarkPassword { origin: origin.clone(), server_id: saved.server_id.clone(), password })
            .filter(BookmarkPassword::is_valid);
        if let Some(entry) = password.as_ref().filter(|_| !hosted) {
            if let Err(error) = live.store.save_bookmark_password(entry) {
                problems.push(error);
            }
        }
        let bookmark = saved.bookmark();
        let index = match previous {
            Some(index) => {
                let server = &mut live.servers[index];
                server.saved = saved;
                server.remembered |= remember;
                index
            }
            None => {
                live.servers.push(LiveServer::new(saved, remember));
                live.servers.len() - 1
            }
        };
        if let Err(error) = live.save_profile() {
            problems.push(error);
        }
        live.connect = ConnectFlow::default();
        live.notice = (!problems.is_empty()).then(|| problems.join(" "));
        for field in [TextField::SetupToken, TextField::ServerPassword, TextField::InvitationCode] {
            self.form.remove(&field);
        }
        self.modal = None;
        self.start_session(index, stored, cx);
        self.focus_server(index, cx);
        if remember && hosted {
            self.edit_hosted_profile(ProfileEdit::SaveServer(bookmark, password), cx);
        }
    }

    // ---------------------------------------------------------------------------------------
    // Sessions
    // ---------------------------------------------------------------------------------------

    pub(crate) fn restore_saved_servers(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_ref().filter(|live| live.identity_ready()) else { return };
        let saved: Vec<_> = live.servers.iter().enumerate()
            .filter(|(_, server)| server.remembered && server.saved.auto_connect && !server.active())
            .map(|(index, server)| (index, live.stored_session(&server.saved)))
            .collect();
        if !self.focused_live().is_some_and(LiveServer::active) {
            if let Some((first, _)) = saved.first() {
                self.focused_server = *first;
            }
        }
        for (index, stored) in saved {
            if let Some(stored) = stored {
                self.start_session(index, stored, cx);
            } else {
                self.sign_in_to_bookmark(index, cx);
            }
        }
    }

    /// A bookmark on a new device has no server session. Discover its ID over trusted TLS
    /// and try the existing identity before asking the user for access or a certificate decision.
    fn sign_in_to_bookmark(&mut self, index: usize, cx: &mut Context<Self>) {
        let live = self.live_mut();
        let Some(identity) = live.identity.clone() else { return };
        let saved = live.servers[index].saved.clone();
        let origin = saved.origin;
        let target = origin.clone();
        let passwords = live.bookmark_passwords(&origin);
        live.servers[index].connecting = Some(cx.spawn(async move |this, cx| {
            let result = run(async move {
                let http = ServerHttp::new(target, saved.trust)?;
                let info = http.server_info().await?;
                if !info.supports_current_protocol() {
                    return Err(Error::ServerOutdated);
                }
                if info.setup_required {
                    return Err(Error::Protocol(t("native.state.live.selectThisServerToFinish").into()));
                }
                let password = if info.password_required {
                    Some(passwords.into_iter().find(|entry| entry.server_id == info.server_id)
                        .ok_or_else(|| Error::Protocol(t("native.state.live.selectThisServerToEnter").into()))?.password)
                } else {
                    None
                };
                let signed_in = authenticate(&http, &info.server_id, &identity, DEVICE_NAME, &IdentityAction::Login { password }).await?;
                Ok((info, signed_in.credentials))
            }).await;
            let _ = this.update(cx, |app, cx| {
                let live = app.live_mut();
                let Some(index) = live.index_of(&origin) else { return };
                let server = &mut live.servers[index];
                server.connecting = None;
                match result {
                    Ok((info, credentials)) => {
                        let stored = StoredSession { server_id: info.server_id.clone(), credentials };
                        server.saved.server_id.clone_from(&info.server_id);
                        let trust = server.saved.trust;
                        server.info = Some(info);
                        if server.remembered {
                            live.profile.known_servers.insert(origin.clone(), KnownServer { server_id: stored.server_id.clone(), trust });
                            live.notice = live.save_server_session(&origin, &stored).and_then(|_| live.save_profile()).err();
                        }
                        app.start_session(index, stored, cx);
                    }
                    Err(error) => {
                        server.error = Some(match error {
                            Error::Trust(_) => t("native.state.live.selectThisServerToCheck").into(),
                            error if error.is_code(ErrorCode::NotFound) => t("native.state.live.selectThisServerToFinish2").into(),
                            error => error.to_string(),
                        });
                    }
                }
                cx.notify();
            });
        }));
    }

    fn start_session(&mut self, index: usize, stored: StoredSession, cx: &mut Context<Self>) {
        let live = self.live_mut();
        let server = &mut live.servers[index];
        if let Some(previous) = server.session.take() {
            runtime().spawn(async move { previous.close().await });
        }
        server.error = None;
        server.view = None;
        let http = match ServerHttp::new(server.saved.origin.clone(), server.saved.trust) {
            Ok(http) => http,
            Err(error) => {
                server.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let info_http = http.clone();
        let (events, mut session_events) = futures::channel::mpsc::unbounded();
        let (forward, mut receiver) = futures::channel::mpsc::unbounded();
        let (status_tx, mut statuses) = futures::channel::mpsc::unbounded();
        let settings = self.voice_settings(index);
        let talking = self.audio_ui.talking;
        let live = self.live_mut();
        let server = &mut live.servers[index];
        if let Some(previous) = server.voice.take() {
            close_voice(previous);
        }
        server.voice_status = None;
        let (handle, voice) = {
            let _guard = runtime().enter();
            let handle = Session::start(http, stored.credentials, events);
            let voice = std::sync::Arc::new(Voice::start(handle.clone(), settings, move |status| {
                let _ = status_tx.unbounded_send(status);
            }));
            voice.set_talking(talking);
            // Voice hears the session on the networking runtime, without waiting for the UI.
            let pump = voice.clone();
            runtime().spawn(async move {
                while let Some(event) = session_events.next().await {
                    match &event {
                        SessionEvent::View(view) => pump.view(view),
                        SessionEvent::Event { generation, event, .. } => pump.event(*generation, event),
                        SessionEvent::Credentials(_) => {}
                    }
                    if forward.unbounded_send(event).is_err() {
                        break;
                    }
                }
            });
            (handle, voice)
        };
        server.session = Some(handle);
        server.voice = Some(voice);
        let origin = server.saved.origin.clone();
        server.events = Some(cx.spawn(async move |this, cx| {
            let info = run(async move { info_http.server_info().await }).fuse();
            futures::pin_mut!(info);
            loop {
                let update = futures::select! {
                    event = receiver.next() => match event {
                        Some(event) => this.update(cx, |app, cx| app.on_session_event(&origin, event, cx)),
                        None => break,
                    },
                    status = statuses.next() => match status {
                        Some(status) => this.update(cx, |app, cx| app.on_voice_status(&origin, status, cx)),
                        None => continue,
                    },
                    result = info => this.update(cx, |app, cx| {
                        if let Ok(info) = result {
                            if let Some(live) = &mut app.live {
                                if let Some(index) = live.index_of(&origin) {
                                    live.servers[index].info = Some(info);
                                    cx.notify();
                                }
                            }
                        }
                    }),
                };
                if update.is_err() {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn on_voice_status(&mut self, origin: &Origin, status: VoiceStatus, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut() else { return };
        let Some(index) = live.index_of(origin) else { return };
        live.servers[index].voice_status = Some(status);
        if index == self.focused_server {
            self.sync_channels();
        }
        cx.notify();
    }

    /// Voice settings for one server: the Audio page plus that server's member volumes.
    pub fn voice_settings(&self, index: usize) -> VoiceSettings {
        let empty = std::collections::HashMap::new();
        let volumes = self
            .live
            .as_ref()
            .and_then(|live| live.servers.get(index).and_then(|s| live.profile.member_volumes.get(&s.saved.server_id)))
            .unwrap_or(&empty);
        super::voice::voice_settings(&self.audio, volumes)
    }

    /// Applies the Audio page to every session's voice.
    pub fn apply_voice_settings(&mut self) {
        let Some(live) = self.live.as_ref() else { return };
        for (index, server) in live.servers.iter().enumerate() {
            if let Some(voice) = server.voice.as_ref() {
                voice.configure(self.voice_settings(index));
            }
        }
    }

    fn on_session_event(&mut self, origin: &Origin, event: SessionEvent, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut() else { return };
        let Some(index) = live.index_of(origin) else { return };
        match event {
            SessionEvent::View(view) => {
                if view.failure == Some(korero_client::Failure::SignInRequired) {
                    // The device credentials are dead; the next connect signs in afresh.
                    live.forget_server_session(origin);
                }
                let server = &mut live.servers[index];
                let cues = events::voice_changes(server.view.as_ref(), &view);
                server.view = Some(view);
                for sound in cues {
                    self.announce_sound(sound);
                }
                self.sync_direct(origin, cx);
                self.sync_custom_emojis(index, cx);
                if index == self.focused_server {
                    self.sync_channels();
                    self.sync_chat(cx);
                    self.sync_server_editor(cx);
                }
                #[cfg(feature = "screen-share")]
                self.sync_screens(cx);
                self.sync_call_window(cx);
                cx.notify();
            }
            SessionEvent::Credentials(credentials) => {
                let server = &live.servers[index];
                if server.remembered {
                    let stored = StoredSession { server_id: server.saved.server_id.clone(), credentials };
                    if let Err(error) = live.save_server_session(origin, &stored) {
                        live.notice = Some(error);
                        cx.notify();
                    }
                }
            }
            SessionEvent::Event { generation, connection_id, event } => {
                let server = &live.servers[index];
                if !server.view.as_ref().is_some_and(|view| view.generation == generation) {
                    return;
                }
                let Some(snapshot) = server.snapshot().filter(|snapshot| snapshot.connection_id == connection_id) else { return };
                let saved = server.saved.clone();
                let poke_owner = (event.kind == "direct.poked").then(|| snapshot.account.id.clone());
                if let Some(notification) = events::from_push(snapshot, &event).filter(|_| {
                    event.kind != "direct.created"
                        && (event.kind != "direct.poked" || !event.payload["senderId"].as_str().is_some_and(|id| self.blocks_direct_peer(origin, id)))
                }) {
                    // The active generation check also excludes late pushes from a closed session.
                    let poke_id = event.payload["id"].as_str().filter(|id| !id.is_empty());
                    if let (Some(owner), Some(id), Incoming::Alert(alert)) = (poke_owner, poke_id, &notification) {
                        if !self.pokes_muted(&saved.server_id, &alert.sender_id) {
                            let address = Address {
                                origin: origin.clone(), server: saved.server_id.clone(), owner, peer: alert.sender_id.clone(),
                            };
                            let poke = LoggedPoke {
                                reference: PokeRef { id: id.to_owned(), sent: false },
                                created_at: korero_client::session::now_ms(), message: alert.message.clone(),
                            };
                            self.record_direct_poke(address, alert.sender_name.clone(), poke, cx);
                        }
                    }
                    self.receive_notification(notification, &saved, cx);
                }
                if index == self.focused_server {
                    self.sync_server_emojis(&event, cx);
                }
                self.custom_emoji_event(origin, &event, cx);
                self.chat_event(origin, generation, &connection_id, &event, cx);
                self.direct_event(origin, &event, cx);
                #[cfg(feature = "screen-share")]
                self.screen_event(origin, generation, &event, cx);
            }
        }
    }

    /// Shows a server, connecting it with stored credentials or the connect dialog.
    pub fn focus_server(&mut self, index: usize, cx: &mut Context<Self>) {
        if index != self.focused_server {
            self.channel_order = Default::default();
            if matches!(self.modal, Some(Modal::MemberAction | Modal::MemberVolume)) {
                self.close_modal(cx);
            }
            self.members.action = Default::default();
        }
        if matches!(self.modal, Some(Modal::CreateChannel | Modal::DeleteChannel(_))) {
            self.close_modal(cx);
        }
        if self.focused_server != index {
            self.channels.clear();
            self.collapsed.clear();
        }
        self.focused_server = index;
        if let Some(live) = self.live.as_mut() {
            if let Some(server) = live.servers.get(index) {
                if !server.active() {
                    let origin = server.saved.origin.clone();
                    match live.stored_session(&server.saved) {
                        Some(stored) => self.start_session(index, stored, cx),
                        None => {
                            // No usable credentials: go through sign-in, which reuses the trust decision.
                            self.open_connect(Some(origin.to_string()), cx);
                            self.connect_submit_address(cx);
                        }
                    }
                }
            }
            self.sync_channels();
        }
        self.show_room(RoomView::Chat, cx);
        #[cfg(feature = "screen-share")]
        self.sync_screens(cx);
        cx.notify();
    }

    /// Closes the connection but keeps the server and its credentials.
    pub fn disconnect_server(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == self.focused_server {
            if matches!(self.modal, Some(Modal::CreateChannel | Modal::DeleteChannel(_) | Modal::MemberAction | Modal::MemberVolume)) {
                self.close_modal(cx);
            }
            self.channel_order = Default::default();
            self.members.action = Default::default();
            self.show_room(RoomView::Chat, cx);
        }
        let Some(live) = self.live.as_mut() else { return };
        let Some(server) = live.servers.get_mut(index) else { return };
        let origin = server.saved.origin.clone();
        let was_online = server.snapshot().is_some();
        server.connecting = None;
        let voice = server.voice.take();
        server.voice_status = None;
        if let Some(session) = server.session.take() {
            runtime().spawn(async move {
                // Voice first, so its transports close on the server while the socket is up.
                if let Some(voice) = voice {
                    close_voice_now(voice).await;
                }
                session.close().await
            });
        }
        server.view = None;
        server.events = None;
        server.error = None;
        if !server.remembered {
            live.servers.remove(index);
            if index < self.focused_server {
                self.focused_server -= 1;
            }
            self.focused_server = self.focused_server.min(live.servers.len().saturating_sub(1));
        }
        self.sync_channels();
        self.direct_disconnected(&origin);
        self.sync_chat(cx);
        #[cfg(feature = "screen-share")]
        self.sync_screens(cx);
        if was_online {
            self.announce_sound(Sound::Disconnect);
        }
        cx.notify();
    }

    /// "Remove server": disconnects, then forgets the server, its device credentials and the
    /// member volumes set there.
    pub fn remove_server(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut() else { return };
        let Some(server) = live.servers.get_mut(index) else { return };
        let origin = server.saved.origin.clone();
        if let Some(hosted) = live.hosted.as_ref().filter(|_| server.remembered) {
            if !hosted.removing(&origin) {
                self.disconnect_server(index, cx);
                self.edit_hosted_profile(ProfileEdit::RemoveServer(origin), cx);
            }
            return;
        }
        server.remembered = false;
        if live.hosted.is_none() {
            live.store.forget_bookmark_password(&origin);
        }
        if self.voice_server() == Some(index) {
            self.voice_channel = None;
        }
        self.forget_server_data(&origin, cx);
        // Not remembered any more, so disconnecting drops it from the list.
        self.disconnect_server(index, cx);
        if self.modal == Some(Modal::RemoveServer(index)) {
            self.modal = None;
        }
        cx.notify();
    }

    pub(crate) fn forget_server_data(&mut self, origin: &Origin, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut() else { return };
        live.forget_server_session(origin);
        if let Some(index) = live.index_of(origin) {
            live.profile.member_volumes.remove(&live.servers[index].saved.server_id);
        }
        self.forget_server_chat(origin);
        self.forget_server_direct(origin);
        self.forget_pokes(origin);
        let live = self.live.as_mut().unwrap();
        if let Err(error) = live.save_profile() {
            live.notice = Some(t_with("native.state.live.couldntSaveServerList", &[("error", &error)]));
        }
        cx.notify();
    }

    /// "Disable auto-connect" / "Enable auto-connect" in a server's menu.
    pub fn set_auto_connect(&mut self, index: usize, enabled: bool, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut() else { return };
        let Some(server) = live.servers.get_mut(index) else { return };
        server.saved.auto_connect = enabled;
        let origin = server.saved.origin.clone();
        if live.hosted.is_some() {
            self.edit_hosted_profile(ProfileEdit::AutoConnect(origin, enabled), cx);
        } else if let Err(error) = live.save_profile() {
            live.notice = Some(t_with("native.state.live.couldntSaveServerList", &[("error", &error)]));
        }
        cx.notify();
    }

    /// The server whose voice channel this client is in, if any.
    pub(crate) fn voice_server(&self) -> Option<usize> {
        let live = self.live.as_ref()?;
        live.servers.iter().position(|server| server.snapshot().is_some_and(|snapshot| snapshot.channel_id.is_some()))
    }

    /// Closes every session, for application shutdown.
    pub fn close_all_sessions(&mut self) -> impl std::future::Future<Output = ()> {
        let servers: Vec<_> = self
            .live
            .as_mut()
            .map(|live| live.servers.iter_mut().filter_map(|s| {
                s.connecting = None;
                s.events = None;
                Some((s.session.take()?, s.voice.take()))
            }).collect())
            .unwrap_or_default();
        run(async move {
            for (session, voice) in servers {
                if let Some(voice) = voice {
                    close_voice_now(voice).await;
                }
                session.close().await;
            }
        })
    }

    pub(crate) fn focused_live(&self) -> Option<&LiveServer> {
        self.live.as_ref().and_then(|live| live.servers.get(self.focused_server))
    }

    pub fn focused_snapshot(&self) -> Option<&korero_client::Snapshot> {
        self.focused_live().and_then(LiveServer::snapshot)
    }

    /// Rebuilds the channel view models from the focused server's snapshot, keeping the
    /// selection, collapsed channels and open dialogs pointed at the same server channels.
    pub fn sync_channels(&mut self) {
        if self.live.is_none() {
            return;
        }
        let remote = |app: &KoreroApp, index: usize| app.channels.get(index).and_then(|c| c.remote_id.clone());
        let selected = remote(self, self.selected_channel);
        let collapsed: HashSet<String> = self.collapsed.iter().filter_map(|&i| remote(self, i)).collect();
        let modal_target = match self.modal {
            Some(Modal::JoinPassword(i) | Modal::DeleteChannel(i)) => remote(self, i),
            _ => None,
        };
        let settings_target = self.channel_editor.as_ref().and_then(|editor| editor.channel_id()).map(str::to_owned);

        let snapshot = self.focused_snapshot().cloned();
        self.channels = snapshot.as_ref().map(channels_from_snapshot).unwrap_or_default();
        // The server reports others' speaking; our own comes from the local microphone, as in
        // the web client, so it shows without a round trip.
        if let Some(own) = snapshot.as_ref().map(|s| s.connection_id.clone()) {
            let talking = self.transmitting();
            for member in self.channels.iter_mut().flat_map(|c| c.members.iter_mut()) {
                if member.connection_id.as_deref() == Some(own.as_str()) {
                    member.speaking = talking;
                }
            }
        }
        let find = |id: &Option<String>| id.as_ref().and_then(|id| self_find(&self.channels, id));
        fn self_find(channels: &[crate::data::Channel], id: &str) -> Option<usize> {
            channels.iter().position(|c| c.remote_id.as_deref() == Some(id))
        }

        self.selected_channel = find(&selected)
            .or_else(|| self.focused_live().and_then(|server| self.remembered_chat_channel(&server.saved.origin))
                .and_then(|id| self_find(&self.channels, id)))
            .or_else(|| snapshot.as_ref().and_then(|s| s.channel_id.as_deref()).and_then(|id| self_find(&self.channels, id)))
            .unwrap_or(0);
        self.collapsed = collapsed.iter().filter_map(|id| self_find(&self.channels, id)).collect();
        self.voice_channel = snapshot.as_ref().and_then(|s| s.channel_id.as_deref()).and_then(|id| self_find(&self.channels, id));
        let me = snapshot.as_ref().and_then(|s| s.me());
        self.muted = me.is_some_and(|m| m.muted || m.admin_muted);
        self.deafened = me.is_some_and(|m| m.deafened || m.admin_deafened);
        self.afk = me.is_some_and(|m| m.afk);
        match self.modal {
            Some(Modal::JoinPassword(_)) => self.modal = find(&modal_target).map(Modal::JoinPassword),
            Some(Modal::DeleteChannel(_)) => {
                self.modal = find(&modal_target).map(Modal::DeleteChannel);
                if self.modal.is_none() {
                    self.channel_delete = Default::default();
                }
            }
            _ => {}
        }
        if matches!(self.room_view, RoomView::ChannelSettings(_)) && snapshot.is_some() {
            if let Some(index) = find(&settings_target).filter(|&index| self.can_edit_channel(index)) {
                self.room_view = RoomView::ChannelSettings(index);
                self.selected_channel = index;
            } else {
                self.room_view = RoomView::Chat;
                self.clear_channel_editor();
            }
        }
    }

    // ---------------------------------------------------------------------------------------
    // Voice channel and presence
    // ---------------------------------------------------------------------------------------

    fn focused_session(&self) -> Option<korero_client::SessionHandle> {
        self.focused_live().and_then(|server| server.session.clone())
    }

    fn report(&mut self, result: Result<(), Error>, cx: &mut Context<Self>) {
        if let Some(live) = self.live.as_mut() {
            live.notice = result.err().map(|error| error.to_string());
            cx.notify();
        }
    }

    /// Joins a voice channel: directly in demo mode, otherwise through the server.
    pub fn join_voice(&mut self, id: usize, password: Option<String>, cx: &mut Context<Self>) {
        if self.live.is_none() {
            self.voice_channel = Some(id);
            self.modal = None;
            cx.notify();
            return;
        }
        let needs_password = self.channels.get(id).is_some_and(|c| c.password);
        if needs_password && password.is_none() {
            self.form.remove(&TextField::ChannelPassword);
            self.live_mut().notice = None;
            self.active_field = Some(TextField::ChannelPassword);
            self.open_modal(Modal::JoinPassword(id), cx);
            return;
        }
        let (Some(session), Some(channel_id)) = (self.focused_session(), self.channels.get(id).and_then(|c| c.remote_id.clone())) else { return };
        #[cfg(feature = "screen-share")]
        if self.voice_server() == Some(self.focused_server) && self.voice_channel != Some(id) {
            self.clear_screens(cx);
        }
        cx.spawn(async move |this, cx| {
            let result = run(async move { session.join(&channel_id, password).await.map(|_| ()) }).await;
            let _ = this.update(cx, |app, cx| {
                if result.is_ok() && matches!(app.modal, Some(Modal::JoinPassword(_))) {
                    app.modal = None;
                    app.form.remove(&TextField::ChannelPassword);
                }
                app.report(result, cx);
            });
        })
        .detach();
    }

    pub fn leave_voice(&mut self, cx: &mut Context<Self>) {
        let focused = self.focused_server;
        self.leave_voice_on(focused, cx);
    }

    /// Leaves the voice channel on the server at `index`.
    pub fn leave_voice_on(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.live.is_none() {
            self.voice_channel = None;
            self.sync_call_window(cx);
            cx.notify();
            return;
        }
        let Some(session) = self.live.as_ref().and_then(|live| live.servers.get(index)).and_then(|server| server.session.clone()) else { return };
        #[cfg(feature = "screen-share")]
        if self.voice_server() == Some(index) {
            self.clear_screens(cx);
        }
        cx.spawn(async move |this, cx| {
            let result = run(async move { session.leave().await.map(|_| ()) }).await;
            let _ = this.update(cx, |app, cx| app.report(result, cx));
        })
        .detach();
    }

    /// Sends a presence change. The toolbar follows the server's answer, not the click.
    pub fn send_presence(&mut self, update: PresenceUpdate, cx: &mut Context<Self>) {
        if self.live.is_none() {
            if let Some(muted) = update.muted {
                self.muted = muted;
            }
            if let Some(deafened) = update.deafened {
                self.deafened = deafened;
            }
            if let Some(afk) = update.afk {
                self.afk = afk;
            }
            cx.notify();
            return;
        }
        let focused = self.focused_server;
        self.send_presence_on(focused, update, cx);
    }

    /// Sends a presence change to the server at `index`, which may not be the focused one.
    pub fn send_presence_on(&mut self, index: usize, update: PresenceUpdate, cx: &mut Context<Self>) {
        let Some(session) = self.live.as_ref().and_then(|live| live.servers.get(index)).and_then(|server| server.session.clone()) else { return };
        cx.spawn(async move |this, cx| {
            let result = run(async move { session.set_presence(update).await }).await;
            let _ = this.update(cx, |app, cx| app.report(result, cx));
        })
        .detach();
    }

    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        let muted = self.focused_snapshot().and_then(|s| s.me()).map_or(self.muted, |m| m.muted);
        self.send_presence(PresenceUpdate { muted: Some(!muted), ..Default::default() }, cx);
    }

    pub fn toggle_deafen(&mut self, cx: &mut Context<Self>) {
        let deafened = self.focused_snapshot().and_then(|s| s.me()).map_or(self.deafened, |m| m.deafened);
        self.send_presence(PresenceUpdate { deafened: Some(!deafened), ..Default::default() }, cx);
    }

    pub fn toggle_afk(&mut self, cx: &mut Context<Self>) {
        self.send_presence(PresenceUpdate { afk: Some(!self.afk), ..Default::default() }, cx);
    }

    pub fn save_afk_message(&mut self, cx: &mut Context<Self>) {
        let message = self.field_text(TextField::AfkMessage);
        self.go_afk_with(&message, cx);
        self.modal = None;
    }

    /// Whether the focused server's channel needs talk power this connection lacks.
    pub fn cannot_talk(&self) -> bool {
        self.focused_snapshot().and_then(|s| s.me()).is_some_and(|me| me.can_talk == Some(false))
    }

    /// Whether this connection has a talk request waiting for a moderator.
    pub fn talk_requested(&self) -> bool {
        self.focused_snapshot().and_then(|s| s.me()).is_some_and(|me| me.talk_request.is_some())
    }

    /// Asks to talk (`talk.request`), or withdraws the request (`talk.cancelRequest`).
    pub fn request_talk(&mut self, message: Option<String>, cancel: bool, cx: &mut Context<Self>) {
        let Some(session) = self.focused_session() else { return };
        cx.spawn(async move |this, cx| {
            let result = run(async move {
                if cancel { session.cancel_talk_request().await } else { session.request_talk(message.as_deref()).await }
            })
            .await;
            let _ = this.update(cx, |app, cx| {
                let sent = result.is_ok();
                app.report(result, cx);
                if sent && app.modal == Some(Modal::TalkRequest) {
                    app.modal = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Sends the talk request dialog's message.
    pub fn send_talk_request_form(&mut self, cx: &mut Context<Self>) {
        let message = self.field_text(TextField::TalkMessage);
        self.request_talk(Some(message), false, cx);
    }

    /// Goes AFK (or stays AFK) showing `message`; empty clears it.
    pub fn go_afk_with(&mut self, message: &str, cx: &mut Context<Self>) {
        let message: String = message.trim().chars().take(120).collect();
        self.send_presence(PresenceUpdate { afk: Some(true), afk_message: Some(message), ..Default::default() }, cx);
    }

    /// Whether the microphone is being sent and picking up sound.
    pub fn transmitting(&self) -> bool {
        match &self.live {
            None => true,
            Some(_) => self.focused_live().and_then(|s| s.voice_status.as_ref()).is_some_and(|s| s.transmitting),
        }
    }

    /// The focused server's voice problem, if any, for the channel pane.
    pub fn voice_error(&self) -> Option<String> {
        if !super::voice::AVAILABLE {
            return self.focused_snapshot()?.channel_id.as_ref().map(|_| t("native.state.live.thisBuildHasNoVoice").into());
        }
        let status = self.focused_live()?.voice_status.as_ref()?;
        status.error.clone().filter(|_| status.mode == VoiceMode::Error)
    }

    /// Display name for the account footer.
    pub fn account_name(&self) -> SharedString {
        match &self.live {
            None => "Ward".into(),
            Some(live) => self
                .focused_snapshot()
                .map(|s| s.account.display_name.clone())
                .unwrap_or_else(|| if live.identity.is_none() || live.username().is_empty() { t("native.state.live.notSignedIn").into() } else { live.username().into() })
                .into(),
        }
    }

    pub fn account_online(&self) -> bool {
        self.live.is_none() || self.focused_snapshot().is_some()
    }

    pub fn server_rows(&self) -> Vec<crate::data::Server> {
        match &self.live {
            None => crate::data::demo_servers(),
            Some(live) => live
                .servers
                .iter()
                .map(|server| crate::data::Server {
                    name: server.saved.name.clone().into(),
                    connected: server.active(),
                    subtitle: server.status().filter(|_| !server.idle()),
                })
                .collect(),
        }
    }

    pub fn server_name(&self) -> SharedString {
        match &self.live {
            None => SharedString::new_static(crate::data::SERVERS.get(self.focused_server).map_or("", |s| s.0)),
            Some(live) => live.servers.get(self.focused_server).map_or_else(|| t("native.state.live.noServer").into(), |s| s.saved.name.clone().into()),
        }
    }

    /// False in live mode while the focused server has no running session: the workspace shows
    /// the "No server connected" states.
    pub fn server_connected(&self) -> bool {
        self.live.is_none() || self.focused_live().is_some_and(LiveServer::active)
    }

    /// The focused session's phase, for the channel pane's empty states.
    pub fn focused_phase(&self) -> Option<Phase> {
        self.focused_live().and_then(|server| {
            if server.connecting.is_some() { Some(Phase::Connecting) } else { server.view.as_ref().map(|view| view.phase) }
        })
    }
}

/// Signs in with the identity, or registers it, following `ConnectFlow.signIn` and `enroll`.
async fn sign_in(
    discovery: &Discovery,
    identity: &korero_client::Identity,
    username: &str,
    token: &str,
    password: Option<String>,
    invitation: Option<String>,
    prompted: bool,
    on_work: &(dyn Fn(WorkState) + Send + Sync),
) -> Result<SignInOutcome, Error> {
    let info = &discovery.info;
    let http = &discovery.http;
    let accepts_token = info.setup_required || info.owner_recovery;
    if accepts_token && !token.is_empty() {
        let password = if info.password_required { password } else { None };
        let action = IdentityAction::Bootstrap { display_name: username.to_owned(), token: token.to_owned(), password: password.clone() };
        return match authenticate(http, &info.server_id, identity, DEVICE_NAME, &action).await {
            Ok(signed_in) => Ok(SignInOutcome::Done(signed_in, password)),
            Err(error) if error.is_code(ErrorCode::NotFound) => Err(Error::Protocol(t("app.setupTokenUnavailable").into())),
            Err(error) if error.is_code(ErrorCode::AuthFailed) => {
                Ok(SignInOutcome::NeedsAccess(Some(t("app.checkSetupToken").into())))
            }
            Err(error) => Err(error),
        };
    }
    let login_password = if info.password_required { password.clone() } else { None };
    match authenticate(http, &info.server_id, identity, DEVICE_NAME, &IdentityAction::Login { password: login_password.clone() }).await {
        Ok(signed_in) => return Ok(SignInOutcome::Done(signed_in, login_password)),
        Err(error) if error.is_code(ErrorCode::AuthFailed) && info.password_required => {
            return Ok(SignInOutcome::WrongPassword(login_password));
        }
        Err(error) if !error.is_code(ErrorCode::NotFound) => return Err(error),
        Err(_) => {}
    }

    // An unknown identity during owner recovery may be the Owner's replacement device, so offer
    // the setup token field first.
    if info.owner_recovery && !prompted {
        return Ok(SignInOutcome::NeedsAccess(None));
    }
    if info.registration == Registration::Disabled {
        return Err(Error::Protocol(t("app.registrationClosed").into()));
    }
    let needs_invitation = info.registration != Registration::Open && invitation.is_none();
    let needs_password = info.password_required && password.is_none() && (!info.invitation_password_bypass || invitation.is_none());
    if needs_invitation || needs_password {
        return Ok(SignInOutcome::NeedsAccess(None));
    }
    let register_password = if info.password_required && (invitation.is_none() || !info.invitation_password_bypass) { password } else { None };
    let action = IdentityAction::Register { display_name: username.to_owned(), invitation: invitation.clone(), password: register_password.clone() };
    match authenticate_with_progress(http, &info.server_id, identity, DEVICE_NAME, &action, on_work).await {
        Ok(signed_in) => Ok(SignInOutcome::Done(signed_in, register_password)),
        Err(error) if error.is_code(ErrorCode::AuthFailed) => {
            let message = if invitation.is_some() { t("app.invitationInvalid") } else { t("native.state.live.checkServerPasswordAndTry") };
            Ok(SignInOutcome::NeedsAccess(Some(message.into())))
        }
        Err(error) => Err(error),
    }
}

/// Closes a voice in the background once nothing else holds it.
fn close_voice(voice: std::sync::Arc<Voice>) {
    runtime().spawn(close_voice_now(voice));
}

async fn close_voice_now(voice: std::sync::Arc<Voice>) {
    // The event pump holds a reference until its session's events end.
    let mut voice = voice;
    for _ in 0..50 {
        match std::sync::Arc::try_unwrap(voice) {
            Ok(owned) => return owned.close().await,
            Err(shared) => voice = shared,
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}
