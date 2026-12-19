//! Live contacts, route selection and delivery. All archive mutations run on the GPUI thread so
//! an in-flight history page cannot overwrite a newer edit or resurrect a deleted message.

mod archive;
mod compose;
mod verification;

use crate::i18n::{t, t_with};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui::{Context, Task};
use korero_client::direct::crypto::{Conversation, DirectContent};
use korero_client::direct::{DirectConnection, DirectCursor, DirectMessage, DirectPeer, MessageRef};
use korero_client::{Error, Event, Identity, Origin, Result, Snapshot};

use crate::app::{KoreroApp, RoomView, Route};
use super::notifications::{events::{Alert, Incoming}, preferences::Sound};
use super::runtime::run;

pub(crate) use archive::{Address, Entry, LoggedPoke, PokeRef, TimelineKey};
use archive::Archive;
use compose::Composer;

#[derive(Default)]
pub(crate) struct DirectUi {
    archive: Archive,
    connections: HashMap<Origin, ConnectionState>,
    routes: HashMap<Address, RouteState>,
    pub active: Option<Address>,
    pub search_open: bool,
    pub safety_route: Option<Address>,
    pub safety_error: Option<String>,
    pub deleting: Option<(Address, MessageRef)>,
    pub error: Option<String>,
    pub composer: Option<Composer>,
    poll: Option<Task<()>>,
}

struct ConnectionState {
    connection_id: String,
    answered: HashMap<String, Instant>,
}

#[derive(Default)]
struct RouteState {
    resolved: Option<Resolved>,
    resolving: bool,
    peer_error: Option<String>,
    waiting: Vec<DirectMessage>,
    history_started: bool,
    history_busy: bool,
    next: Option<DirectCursor>,
    history_error: Option<String>,
    proof: Option<(String, Instant)>,
    verified_online: bool,
    typing: Option<Instant>,
    block_busy: bool,
}

#[derive(Clone)]
struct Resolved {
    peer: DirectPeer,
    conversation: Conversation,
}

#[derive(Clone)]
struct Online {
    origin: Origin,
    server: String,
    owner: String,
    connection_id: String,
    rpc: DirectConnection,
    identity: Identity,
}

impl Online {
    fn address(&self, peer: &str) -> Address {
        Address { origin: self.origin.clone(), server: self.server.clone(), owner: self.owner.clone(), peer: peer.into() }
    }

    async fn resolve(&self, peer_id: &str) -> Result<Resolved> {
        let peer = self.rpc.peer(peer_id).await?;
        let conversation = Conversation::new(&self.server, &self.owner, self.identity.clone(), &peer)?;
        Ok(Resolved { peer, conversation })
    }
}

pub(crate) struct Contact {
    pub address: Address,
    pub name: String,
    pub online: bool,
    pub unread: usize,
    pub blocked: bool,
}

impl KoreroApp {
    pub(crate) fn open_direct_archive(&mut self) {
        self.direct = DirectUi::default();
        if let Some(live) = &self.live {
            self.direct.archive = Archive::open(&live.store, live.identity.as_ref());
        }
    }

    pub(crate) fn forget_direct_archive(&mut self) {
        self.direct.archive.forget();
        self.direct = DirectUi::default();
    }

    pub(crate) fn direct_disconnected(&mut self, origin: &Origin) {
        self.direct.connections.remove(origin);
        self.direct.routes.retain(|address, _| &address.origin != origin);
        if self.direct.connections.is_empty() {
            self.direct.poll = None;
        }
    }

    pub(crate) fn forget_server_direct(&mut self, origin: &Origin) {
        self.direct_disconnected(origin);
        self.direct.archive.routes.retain(|route| &route.address.origin != origin);
        self.save_direct_archive();
    }

    fn direct_online(&self, origin: &Origin) -> Option<Online> {
        let live = self.live.as_ref()?;
        let server = &live.servers[live.index_of(origin)?];
        let snapshot = server.snapshot()?;
        snapshot.direct_messages.as_ref()?;
        let rpc = DirectConnection::new(server.session.clone()?, server.view.as_ref()?.generation, snapshot.connection_id.clone());
        Some(Online {
            origin: origin.clone(), server: server.saved.server_id.clone(), owner: snapshot.account.id.clone(),
            connection_id: snapshot.connection_id.clone(), rpc, identity: live.identity.clone()?,
        })
    }

    fn direct_current(&self, online: &Online) -> bool {
        self.direct.connections.get(&online.origin).is_some_and(|state| state.connection_id == online.connection_id)
    }

    pub(crate) fn direct_snapshot(&self, address: &Address) -> Option<&Snapshot> {
        let live = self.live.as_ref()?;
        let server = &live.servers[live.index_of(&address.origin)?];
        let snapshot = server.snapshot()?;
        (server.saved.server_id == address.server && snapshot.account.id == address.owner).then_some(snapshot)
    }

    pub(crate) fn peer_online(&self, address: &Address) -> bool {
        self.direct_snapshot(address).is_some_and(|snapshot| snapshot.presence.iter().any(|person| person.account_id == address.peer))
    }

    fn server_blocks(&self, address: &Address) -> Option<bool> {
        let dm = self.direct_snapshot(address)?.direct_messages.as_ref()?;
        Some(dm.blocked_accounts.contains(&address.peer))
    }

    pub(crate) fn blocks_direct_peer(&self, origin: &Origin, peer: &str) -> bool {
        self.direct_online(origin).is_some_and(|online| self.contact_blocked(&online.address(peer)))
    }

    pub(crate) fn contact_blocked(&self, address: &Address) -> bool {
        let group = self.direct.archive.group(address);
        if group.is_empty() {
            self.server_blocks(address) == Some(true)
        } else {
            group.iter().any(|route| route.block == Some(true) || self.server_blocks(&route.address) == Some(true))
        }
    }

    pub(crate) fn contact_addresses(&self, address: &Address) -> Vec<Address> {
        self.direct.archive.group(address).into_iter().map(|route| route.address.clone()).collect()
    }

    pub(crate) fn direct_routes(&self, address: &Address) -> Vec<(Address, bool, bool)> {
        self.direct.archive.group(address).into_iter().map(|route| {
            let online = self.peer_online(&route.address);
            let available = self.route_can_send(&route.address, online);
            (route.address.clone(), online, available)
        }).collect()
    }

    pub(crate) fn direct_server_name(&self, origin: &Origin) -> String {
        self.live.as_ref().and_then(|live| live.index_of(origin).map(|i| live.servers[i].saved.name.clone()))
            .unwrap_or_else(|| origin.to_string())
    }

    fn route_can_send(&self, address: &Address, online: bool) -> bool {
        let Some(snapshot) = self.direct_snapshot(address) else { return false };
        let Some(policy) = &snapshot.direct_messages else { return false };
        let Some(route) = self.direct.archive.route(address) else { return false };
        let Some(state) = self.direct.routes.get(address) else { return false };
        !route.key_changed && state.resolved.is_some() && snapshot.can_send_direct()
            && if online { !route.proved || state.verified_online } else { policy.accepts_offline() }
    }

    pub(crate) fn direct_destinations(&self, address: &Address) -> Vec<Address> {
        if self.contact_blocked(address) {
            return Vec::new();
        }
        let preferred = self.focused_live().map(|server| &server.saved.origin);
        let mut routes = self.direct.archive.group(address);
        routes.sort_by_key(|route| (
            !self.peer_online(&route.address), preferred != Some(&route.address.origin),
            std::cmp::Reverse(route.last_message_at), &route.address,
        ));
        routes.into_iter().filter(|route| self.route_can_send(&route.address, self.peer_online(&route.address)))
            .map(|route| route.address.clone()).collect()
    }

    pub(crate) fn contact(&self, address: &Address) -> Option<Contact> {
        let group = self.direct.archive.group(address);
        let recent = group.iter().max_by_key(|route| route.last_message_at)?;
        let online = group.iter().any(|route| !route.key_changed && self.peer_online(&route.address)
            && (!route.proved || self.direct.routes.get(&route.address).is_some_and(|state| state.verified_online)));
        Some(Contact {
            address: address.clone(), name: recent.name.clone(), online,
            blocked: self.contact_blocked(address), unread: group.iter().map(|route| route.unread).sum(),
        })
    }

    pub(crate) fn contacts(&self) -> Vec<Contact> {
        let mut seen = HashSet::new();
        let mut contacts: Vec<_> = self.direct.archive.routes.iter()
            .filter(|route| route.last_message_at.is_some() && !route.closed)
            .filter(|route| route.linked_key().is_none_or(|key| seen.insert(key)))
            .filter_map(|route| self.contact(&route.address)).collect();
        contacts.sort_by_cached_key(|contact| (contact.name.to_lowercase(), contact.address.clone()));
        contacts
    }

    pub(crate) fn direct_selected(&self, address: &Address) -> bool {
        self.route == Route::Workspace && self.room_view == RoomView::LiveContact
            && self.direct.active.as_ref().is_some_and(|current| self.contact_addresses(current).contains(address))
    }

    pub(crate) fn open_direct_peer(&mut self, origin: &Origin, account: &str, name: &str, cx: &mut Context<Self>) {
        let Some(online) = self.direct_online(origin).filter(|online| online.owner != account) else { return };
        let address = online.address(account);
        self.direct.archive.remember(address.clone(), name.into());
        self.open_direct_contact(address, cx);
    }

    pub(crate) fn open_direct_contact(&mut self, address: Address, cx: &mut Context<Self>) {
        let Some(contact) = self.contact(&address) else { return };
        for route in self.contact_addresses(&address) {
            if let Some(entry) = self.direct.archive.route_mut(&route) {
                entry.unread = 0;
            }
            self.resolve_direct(&route, cx);
            self.direct_history(&route, false, cx);
        }
        if self.direct.active.as_ref() != Some(&contact.address) {
            self.direct.error = None;
            self.open_direct_composer(cx);
        }
        self.direct.active = Some(contact.address);
        self.direct.search_open = false;
        self.show_room(RoomView::LiveContact, cx);
    }

    pub(crate) fn close_direct_contact(&mut self, address: &Address, cx: &mut Context<Self>) {
        let selected = self.direct_selected(address);
        for address in self.contact_addresses(address) {
            if let Some(route) = self.direct.archive.route_mut(&address) {
                route.closed = true;
                route.unread = 0;
            }
        }
        self.save_direct_archive();
        if selected {
            self.show_room(RoomView::Chat, cx);
        }
        cx.notify();
    }

    pub(crate) fn save_direct_archive(&mut self) -> bool {
        match self.direct.archive.save() {
            Ok(()) => true,
            Err(error) => {
                self.direct.error = Some(t_with("native.state.direct.couldntSaveDirectMessagesOn", &[("error", &error)]));
                false
            }
        }
    }

    pub(crate) fn record_direct_poke(&mut self, address: Address, name: String, poke: LoggedPoke, cx: &mut Context<Self>) {
        if self.direct.archive.remember(address, name).record_poke(poke) {
            self.save_direct_archive();
            cx.notify();
        }
    }

    pub(crate) fn sync_direct(&mut self, origin: &Origin, cx: &mut Context<Self>) {
        let Some(online) = self.direct_online(origin) else {
            self.direct_disconnected(origin);
            return;
        };
        let new_connection = !self.direct_current(&online);
        if new_connection {
            self.direct_disconnected(origin);
            self.direct.connections.insert(origin.clone(), ConnectionState {
                connection_id: online.connection_id.clone(), answered: HashMap::new(),
            });
            self.receive_direct_pending(online.clone(), cx);
            if self.direct_snapshot(&online.address("")).and_then(|s| s.direct_messages.as_ref()).is_some_and(|dm| dm.persistent) {
                self.load_direct_inbox(online.clone(), cx);
            }
        }
        let present: HashSet<_> = self.direct_snapshot(&online.address("")).into_iter()
            .flat_map(|snapshot| &snapshot.presence).map(|presence| presence.account_id.clone()).collect();
        for (address, state) in &mut self.direct.routes {
            if address.origin == *origin && !present.contains(&address.peer) {
                state.verified_online = false;
                state.proof = None;
                state.typing = None;
            }
        }
        if let Some(active) = self.direct.active.clone() {
            for route in self.contact_addresses(&active).into_iter().filter(|route| &route.origin == origin) {
                self.resolve_direct(&route, cx);
                self.direct_history(&route, false, cx);
            }
        }
        self.sync_direct_blocks(origin, cx);
        self.poll_direct_proofs(cx);
        if self.direct.poll.is_none() {
            let executor = cx.background_executor().clone();
            self.direct.poll = Some(cx.spawn(async move |this, cx| loop {
                executor.timer(Duration::from_secs(5)).await;
                if this.update(cx, |app, cx| app.poll_direct_proofs(cx)).is_err() {
                    break;
                }
            }));
        }
    }

    fn load_direct_inbox(&mut self, online: Online, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let rpc = online.rpc.clone();
            let Ok(inbox) = run(async move { rpc.inbox().await }).await else { return };
            let _ = this.update(cx, |app, cx| {
                if !app.direct_current(&online) { return }
                for entry in inbox.into_iter().filter(|entry| entry.account_id != online.owner) {
                    let address = online.address(&entry.account_id);
                    let route = app.direct.archive.remember(address.clone(), entry.display_name);
                    if route.last_message_at.is_none() {
                        route.last_message_at = Some(entry.last_message_at);
                        app.direct_history(&address, false, cx);
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    fn resolve_direct(&mut self, address: &Address, cx: &mut Context<Self>) {
        let Some(online) = self.direct_online(&address.origin).filter(|online| online.address(&address.peer) == *address) else { return };
        let state = self.direct.routes.entry(address.clone()).or_default();
        if state.resolved.is_some() || state.resolving || state.peer_error.is_some() {
            return;
        }
        state.resolving = true;
        let address = address.clone();
        cx.spawn(async move |this, cx| {
            let request = online.clone();
            let peer = address.peer.clone();
            let result = run(async move { request.resolve(&peer).await }).await;
            let _ = this.update(cx, |app, cx| {
                if !app.direct_current(&online) { return }
                app.direct.routes.entry(address.clone()).or_default().resolving = false;
                match result {
                    Ok(resolved) if app.accept_direct_peer(&address, &resolved) => {
                        let state = app.direct.routes.entry(address.clone()).or_default();
                        state.resolved = Some(resolved.clone());
                        let packets = std::mem::take(&mut state.waiting);
                        app.archive_direct_packets(&address, &resolved, packets, true, cx);
                    }
                    Ok(_) => {}
                    Err(error) => app.direct.routes.entry(address).or_default().peer_error = Some(error.to_string()),
                }
                app.poll_direct_proofs(cx);
                cx.notify();
            });
        }).detach();
    }

    fn accept_direct_peer(&mut self, address: &Address, resolved: &Resolved) -> bool {
        let Some(route) = self.direct.archive.route_mut(address) else { return true };
        if route.check_key(&resolved.peer.public_key, resolved.conversation.safety_code()) {
            route.name.clone_from(&resolved.peer.display_name);
            true
        } else {
            self.direct.routes.entry(address.clone()).or_default().resolved = None;
            self.save_direct_archive();
            false
        }
    }

    fn archive_direct_packets(&mut self, address: &Address, resolved: &Resolved, packets: Vec<DirectMessage>, live: bool, cx: &mut Context<Self>) -> bool {
        if packets.is_empty() || !self.accept_direct_peer(address, resolved) {
            return true;
        }
        let blocked = self.contact_blocked(address);
        let selected = self.direct_selected(address);
        let mut alerts = Vec::new();
        let route = self.direct.archive.remember(address.clone(), resolved.peer.display_name.clone());
        let mut changed = false;
        for packet in packets {
            let incoming = packet.reference.sender_id == address.peer;
            if blocked && incoming {
                continue;
            }
            let Ok(text) = resolved.conversation.decrypt(&packet) else {
                self.direct.error = Some(t("native.state.direct.directMessageCouldNotBe").into());
                continue;
            };
            let content = DirectContent::decode(text);
            let preview = content.text.chars().take(1200).collect::<String>();
            route.public_key.get_or_insert_with(|| resolved.peer.public_key.clone());
            let created = route.record(&packet, content, live) && packet.edited_at.is_none();
            changed = true;
            if live && incoming && created && !selected {
                route.unread = route.unread.saturating_add(1);
                alerts.push(Alert {
                    sound: Sound::DirectMessage, sender_id: address.peer.clone(), sender_name: route.name.clone(),
                    channel_id: None, channel_name: None, message: (!preview.is_empty()).then_some(preview),
                });
            }
        }
        // Also retry saving previously received rows when the offline queue is still unacknowledged.
        let saved = (!changed && !live) || self.save_direct_archive();
        if let Some(server) = self.live.as_ref().and_then(|live| live.index_of(&address.origin).map(|i| live.servers[i].saved.clone())) {
            for alert in alerts {
                self.receive_notification(Incoming::Alert(alert), &server, cx);
            }
        }
        cx.notify();
        saved
    }

    fn receive_direct_pending(&mut self, online: Online, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let connection = online.clone();
                let result = run(async move {
                    let pending = connection.rpc.pending().await?;
                    let mut groups: HashMap<String, Vec<DirectMessage>> = HashMap::new();
                    for packet in pending.into_iter().filter(|packet| packet.reference.recipient_id == connection.owner) {
                        groups.entry(packet.reference.sender_id.clone()).or_default().push(packet);
                    }
                    let mut resolved = Vec::with_capacity(groups.len());
                    for (peer, packets) in groups {
                        let address = connection.address(&peer);
                        let sender = match connection.resolve(&peer).await {
                            Ok(sender) => Some(sender),
                            Err(Error::Identity(_)) => None,
                            Err(error) if error.is_code(korero_client::ErrorCode::NotFound) => None,
                            Err(error) => return Err(error),
                        };
                        resolved.push((address, sender, packets));
                    }
                    Ok::<_, Error>(resolved)
                }).await;
                let Ok(groups) = result else { break };
                if groups.is_empty() {
                    break;
                }
                let ids: Vec<_> = groups.iter().flat_map(|(_, _, packets)| packets.iter().map(|packet| packet.reference.id.clone())).collect();
                let applied = this.update(cx, |app, cx| {
                    if !app.direct_current(&online) { return false }
                    let mut saved = true;
                    for (address, sender, packets) in groups {
                        if let Some(sender) = sender {
                            saved &= app.archive_direct_packets(&address, &sender, packets, true, cx);
                            if app.accept_direct_peer(&address, &sender) {
                                app.direct.routes.entry(address).or_default().resolved = Some(sender);
                            }
                        }
                    }
                    app.poll_direct_proofs(cx);
                    saved
                }).unwrap_or(false);
                if !applied {
                    break;
                }
                let rpc = online.rpc.clone();
                if run(async move { rpc.acknowledge(&ids).await }).await.is_err() {
                    break;
                }
            }
        }).detach();
    }

    fn direct_history(&mut self, address: &Address, older: bool, cx: &mut Context<Self>) {
        if !self.direct_snapshot(address).and_then(|s| s.direct_messages.as_ref()).is_some_and(|dm| dm.persistent) {
            return;
        }
        let Some(online) = self.direct_online(&address.origin) else { return };
        let state = self.direct.routes.entry(address.clone()).or_default();
        if state.history_busy || (!older && state.history_started) || (older && state.next.is_none() && state.history_error.is_none()) {
            return;
        }
        state.history_started = true;
        state.history_busy = true;
        state.history_error = None;
        let before = state.next.clone().filter(|_| older);
        let cached = state.resolved.clone();
        let address = address.clone();
        cx.spawn(async move |this, cx| {
            let request = online.clone();
            let peer = address.peer.clone();
            let result = run(async move {
                let sender = match cached { Some(sender) => sender, None => request.resolve(&peer).await? };
                let page = request.rpc.history(&peer, before.as_ref()).await?;
                Ok::<_, Error>((sender, page))
            }).await;
            let _ = this.update(cx, |app, cx| {
                if !app.direct_current(&online) { return }
                let state = app.direct.routes.entry(address.clone()).or_default();
                state.history_busy = false;
                match result {
                    Ok((sender, page)) => {
                        state.next = page.next;
                        if app.accept_direct_peer(&address, &sender) {
                            app.direct.routes.entry(address.clone()).or_default().resolved = Some(sender.clone());
                            app.archive_direct_packets(&address, &sender, page.messages, false, cx);
                        }
                    }
                    Err(error) => state.history_error = Some(error.to_string()),
                }
                app.poll_direct_proofs(cx);
                cx.notify();
            });
        }).detach();
    }

    pub(crate) fn older_direct(&mut self, address: &Address, cx: &mut Context<Self>) {
        for route in self.contact_addresses(address) {
            self.direct_history(&route, true, cx);
        }
    }

    pub(crate) fn direct_history_status(&self, address: &Address) -> (bool, bool, Option<String>) {
        let group = self.direct.archive.group(address);
        let mut states = group.iter().filter_map(|route| self.direct.routes.get(&route.address));
        states.by_ref().fold((false, false, None), |(older, busy, error), state| {
            (older || state.next.is_some(), busy || state.history_busy, error.or_else(|| state.history_error.clone()))
        })
    }

    pub(crate) fn direct_event(&mut self, origin: &Origin, event: &Event, cx: &mut Context<Self>) {
        let Some(online) = self.direct_online(origin) else { return };
        match event.kind.as_str() {
            "direct.created" | "direct.edited" => {
                let Ok(packet) = serde_json::from_value::<DirectMessage>(event.payload.clone()) else { return };
                let Some(peer) = packet.reference.peer(&online.owner) else { return };
                let address = online.address(peer);
                let state = self.direct.routes.entry(address.clone()).or_default();
                state.typing = None;
                if let Some(resolved) = state.resolved.clone() {
                    self.archive_direct_packets(&address, &resolved, vec![packet], true, cx);
                    self.poll_direct_proofs(cx);
                } else if state.waiting.len() < 200 {
                    state.waiting.push(packet);
                    self.resolve_direct(&address, cx);
                }
            }
            "direct.deleted" => {
                let Ok(reference) = serde_json::from_value::<MessageRef>(event.payload.clone()) else { return };
                let Some(peer) = reference.peer(&online.owner) else { return };
                let address = online.address(peer);
                self.direct.archive.remember(address, String::new()).remove(reference);
                self.save_direct_archive();
                cx.notify();
            }
            "direct.contactProof" => {
                if let Ok(proof) = serde_json::from_value(event.payload.clone()) {
                    self.receive_direct_proof(online, proof, cx);
                }
            }
            "chat.typing" if event.payload["channelId"].is_null() => {
                let Some(peer) = event.payload["accountId"].as_str().filter(|peer| *peer != online.owner) else { return };
                let address = online.address(peer);
                if self.direct.archive.route(&address).is_some() && !self.contact_blocked(&address) {
                    self.direct.routes.entry(address).or_default().typing = Some(Instant::now());
                    let timer = cx.background_executor().timer(Duration::from_secs(6));
                    cx.spawn(async move |this, cx| {
                        timer.await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }).detach();
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    pub(crate) fn direct_typing(&self, address: &Address) -> bool {
        !self.contact_blocked(address) && self.direct.archive.group(address).iter().any(|route| {
            self.direct.routes.get(&route.address).is_some_and(|state| {
                (!route.proved || state.verified_online) && state.typing.is_some_and(|at| at.elapsed() < Duration::from_secs(6))
            })
        })
    }

    pub(crate) fn direct_search(&self, query: &str) -> Vec<(Address, MessageRef, String, String)> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        let mut matches: Vec<_> = self.direct.archive.routes.iter().flat_map(|route| {
            route.messages.iter().filter(|entry| entry.content.text.to_lowercase().contains(&query))
                .map(|entry| (entry.created_at, route.address.clone(), entry.reference.clone(), route.name.clone(), entry.content.text.clone()))
        }).collect();
        matches.sort_by_key(|(created, ..)| std::cmp::Reverse(*created));
        matches.into_iter().take(50).map(|(_, address, reference, name, text)| (address, reference, name, text)).collect()
    }

    pub(crate) fn show_direct_result(&mut self, address: Address, reference: &MessageRef, cx: &mut Context<Self>) {
        self.open_direct_contact(address.clone(), cx);
        let count = self.direct.archive.timeline(&address).len();
        if let Some(room) = &mut self.direct.composer {
            room.limit = room.limit.max(count);
        }
        self.sync_direct_rows(&address);
        if let Some(room) = &self.direct.composer {
            if let Some(index) = room.rows.iter().position(|(route, key)| {
                *route == address && matches!(key, TimelineKey::Message(message) if message == reference)
            }) {
                room.list.scroll_to_reveal_item(index);
            }
        }
        self.active_field = None;
        cx.notify();
    }

    pub(crate) fn block_direct_contact(&mut self, address: &Address, blocked: bool, cx: &mut Context<Self>) {
        let mut origins = HashSet::new();
        for address in self.contact_addresses(address) {
            if let Some(route) = self.direct.archive.route_mut(&address) {
                route.block = Some(blocked);
                route.block_confirmed = false;
                if blocked { route.unread = 0 }
                origins.insert(address.origin);
            }
        }
        self.save_direct_archive();
        for origin in origins {
            self.sync_direct_blocks(&origin, cx);
        }
        cx.notify();
    }

    fn sync_direct_blocks(&mut self, origin: &Origin, cx: &mut Context<Self>) {
        let Some(online) = self.direct_online(origin) else { return };
        let addresses: Vec<_> = self.direct.archive.routes.iter()
            .filter(|route| online.address(&route.address.peer) == route.address && route.block.is_some())
            .map(|route| route.address.clone()).collect();
        for address in addresses {
            let Some(server_blocked) = self.server_blocks(&address) else { continue };
            let state = self.direct.routes.entry(address.clone()).or_default();
            if state.block_busy { continue }
            let route = self.direct.archive.route_mut(&address).unwrap();
            let blocked = route.block == Some(true);
            if blocked && server_blocked && !route.block_confirmed {
                route.block_confirmed = true;
                self.save_direct_archive();
                continue;
            }
            if blocked && route.block_confirmed {
                if !server_blocked {
                    route.block = None;
                    route.block_confirmed = false;
                    self.save_direct_archive();
                }
                continue;
            }
            state.block_busy = true;
            let online = online.clone();
            cx.spawn(async move |this, cx| {
                let (rpc, peer) = (online.rpc.clone(), address.peer.clone());
                let result = run(async move { rpc.block(&peer, blocked).await }).await;
                let _ = this.update(cx, |app, cx| {
                    if !app.direct_current(&online) { return }
                    app.direct.routes.entry(address.clone()).or_default().block_busy = false;
                    let Some(route) = app.direct.archive.route_mut(&address) else { return };
                    if route.block != Some(blocked) {
                        app.sync_direct_blocks(&online.origin, cx);
                    } else if let Err(error) = result {
                        app.direct.error = Some(error.to_string());
                    } else if !blocked {
                        route.block = None;
                        app.save_direct_archive();
                    } else if app.server_blocks(&address) == Some(true) {
                        app.sync_direct_blocks(&online.origin, cx);
                    }
                    cx.notify();
                });
            }).detach();
        }
    }
}
