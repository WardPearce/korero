//! Local direct messages and poke history, scoped to the device identity and server account.

use crate::i18n::t;
use std::collections::HashSet;
use std::path::PathBuf;

use korero_client::direct::crypto::DirectContent;
use korero_client::direct::{DirectMessage, MessageRef};
use korero_client::{Identity, Origin};
use serde::{Deserialize, Serialize};

use crate::state::store::{write_private, Store};

const MAX_POKES_PER_ROUTE: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize, Serialize)]
pub(crate) struct Address {
    pub origin: Origin,
    pub server: String,
    pub owner: String,
    pub peer: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Entry {
    pub reference: MessageRef,
    pub created_at: i64,
    pub edited_at: Option<i64>,
    pub content: DirectContent,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct PokeRef {
    pub id: String,
    pub sent: bool,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct LoggedPoke {
    #[serde(flatten)]
    pub reference: PokeRef,
    pub created_at: i64,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TimelineKey {
    Message(MessageRef),
    Poke(PokeRef),
}

pub(super) enum TimelineEntry<'a> {
    Message(&'a Entry),
    Poke(&'a LoggedPoke),
}

impl TimelineEntry<'_> {
    pub fn key(&self) -> TimelineKey {
        match self {
            Self::Message(entry) => TimelineKey::Message(entry.reference.clone()),
            Self::Poke(entry) => TimelineKey::Poke(entry.reference.clone()),
        }
    }

    fn order(&self) -> (i64, bool, &str, bool) {
        match self {
            Self::Message(entry) => (entry.created_at, true, &entry.reference.id, false),
            Self::Poke(entry) => (entry.created_at, false, &entry.reference.id, entry.reference.sent),
        }
    }
}

#[derive(Deserialize, Serialize)]
pub(crate) struct ContactRoute {
    pub address: Address,
    pub name: String,
    pub public_key: Option<String>,
    pub safety_pin: Option<String>,
    pub proved: bool,
    pub key_changed: bool,
    pub closed: bool,
    pub block: Option<bool>,
    pub block_confirmed: bool,
    pub last_message_at: Option<i64>,
    pub messages: Vec<Entry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pokes: Vec<LoggedPoke>,
    #[serde(skip)]
    deleted: HashSet<MessageRef>,
    #[serde(skip)]
    pub unread: usize,
}

impl ContactRoute {
    fn new(address: Address, name: String) -> Self {
        Self {
            address, name, public_key: None, safety_pin: None, proved: false, key_changed: false,
            closed: false, block: None, block_confirmed: false, last_message_at: None,
            messages: Vec::new(), pokes: Vec::new(), deleted: HashSet::new(), unread: 0,
        }
    }

    pub fn linked_key(&self) -> Option<&str> {
        self.public_key.as_deref().filter(|_| self.proved && !self.key_changed)
    }

    pub fn check_key(&mut self, public_key: &str, code: &str) -> bool {
        if self.public_key.as_deref().is_some_and(|key| key != public_key)
            || self.safety_pin.as_deref().is_some_and(|pin| pin != code)
        {
            self.key_changed = true;
        }
        !self.key_changed
    }

    /// Returns whether a new message was inserted. An older page cannot undo a live edit or deletion.
    pub fn record(&mut self, packet: &DirectMessage, content: DirectContent, live: bool) -> bool {
        let reference = &packet.reference;
        if reference.peer(&self.address.owner) != Some(self.address.peer.as_str()) || self.deleted.contains(reference) {
            return false;
        }
        if let Some(known) = self.messages.iter_mut().find(|entry| entry.reference == *reference) {
            if packet.edited_at > known.edited_at {
                known.edited_at = packet.edited_at;
                known.content = content;
            }
            return false;
        }
        let Some(created_at) = packet.created_at else { return false };
        self.last_message_at = self.last_message_at.max(Some(created_at));
        if live && packet.edited_at.is_none() {
            self.closed = false;
        }
        self.messages.push(Entry { reference: reference.clone(), created_at, edited_at: packet.edited_at, content });
        true
    }

    pub fn remove(&mut self, reference: MessageRef) {
        self.messages.retain(|entry| entry.reference != reference);
        self.deleted.insert(reference);
    }

    pub fn record_poke(&mut self, poke: LoggedPoke) -> bool {
        if self.pokes.iter().any(|known| known.reference == poke.reference) {
            return false;
        }
        self.closed = false;
        self.last_message_at = self.last_message_at.max(Some(poke.created_at));
        self.pokes.push(poke);
        self.pokes.sort_by_key(|poke| poke.created_at);
        self.pokes.drain(..self.pokes.len().saturating_sub(MAX_POKES_PER_ROUTE));
        true
    }
}

#[derive(Default)]
pub(crate) struct Archive {
    pub routes: Vec<ContactRoute>,
    path: Option<PathBuf>,
}

impl Archive {
    pub fn open(store: &Store, identity: Option<&Identity>) -> Self {
        let path = identity.and_then(|identity| store.path(&format!("direct-{}.json", identity.public_key())));
        let routes = path.as_ref().and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        Self { routes, path }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = self.path.as_deref().ok_or(t("native.state.direct.archive.noDirectMessageArchiveIs"))?;
        let contents = serde_json::to_string(&self.routes).map_err(|error| error.to_string())?;
        write_private(path, &contents)
    }

    pub fn forget(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
        self.routes.clear();
    }

    pub fn route(&self, address: &Address) -> Option<&ContactRoute> {
        self.routes.iter().find(|route| &route.address == address)
    }

    pub fn route_mut(&mut self, address: &Address) -> Option<&mut ContactRoute> {
        self.routes.iter_mut().find(|route| &route.address == address)
    }

    pub fn remember(&mut self, address: Address, name: String) -> &mut ContactRoute {
        let index = self.routes.iter().position(|route| route.address == address).unwrap_or(self.routes.len());
        if index == self.routes.len() {
            self.routes.push(ContactRoute::new(address, name));
        } else if !name.is_empty() {
            self.routes[index].name = name;
        }
        &mut self.routes[index]
    }

    pub fn group(&self, address: &Address) -> Vec<&ContactRoute> {
        let Some(route) = self.route(address) else { return Vec::new() };
        match route.linked_key() {
            Some(key) => self.routes.iter().filter(|candidate| candidate.linked_key() == Some(key)).collect(),
            None => vec![route],
        }
    }

    pub fn timeline(&self, address: &Address) -> Vec<(&Address, TimelineEntry<'_>)> {
        let mut entries: Vec<_> = self.group(address).into_iter().flat_map(|route| {
            route.messages.iter().map(TimelineEntry::Message)
                .chain(route.pokes.iter().map(TimelineEntry::Poke))
                .map(|entry| (&route.address, entry))
        }).collect();
        entries.sort_by(|(a, entry), (b, other)| entry.order().cmp(&other.order()).then_with(|| a.cmp(b)));
        entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn packet(edited: Option<i64>) -> DirectMessage {
        serde_json::from_value(json!({
            "id": "id", "senderId": "peer", "recipientId": "owner", "createdAt": 1,
            "editedAt": edited, "nonce": "", "ciphertext": "", "signature": ""
        })).unwrap()
    }

    #[test]
    fn history_cannot_overwrite_an_edit_or_restore_a_deleted_message() {
        let address = Address {
            origin: korero_client::server_origin("test.example").unwrap(),
            server: "server".into(), owner: "owner".into(), peer: "peer".into(),
        };
        let mut archive = Archive::default();
        let route = archive.remember(address, "Contact".into());
        assert!(route.record(&packet(Some(2)), DirectContent::decode("edited".into()), true));
        assert!(!route.record(&packet(None), DirectContent::decode("original".into()), false));
        assert_eq!(route.messages[0].content.text, "edited");
        route.remove(packet(None).reference);
        assert!(!route.record(&packet(Some(2)), DirectContent::decode("edited".into()), false));
        assert!(route.messages.is_empty());
    }

    #[test]
    fn poke_history_survives_reload_and_merges_with_messages_only_on_its_route() {
        let address = Address {
            origin: korero_client::server_origin("test.example").unwrap(),
            server: "server".into(), owner: "owner".into(), peer: "peer".into(),
        };
        let other = Address { origin: korero_client::server_origin("other.example").unwrap(), ..address.clone() };
        let mut archive = Archive::default();
        let route = archive.remember(address.clone(), "Contact".into());
        route.record(&packet(None), DirectContent::decode("Before".into()), false);
        let old_archive = serde_json::to_string(&archive.routes).unwrap();
        assert!(!old_archive.contains("pokes"));
        archive.routes = serde_json::from_str(&old_archive).unwrap();

        let route = archive.route_mut(&address).unwrap();
        let received = PokeRef { id: "received".into(), sent: false };
        let sent = PokeRef { id: "sent".into(), sent: true };
        let incoming_poke = || LoggedPoke {
            reference: received.clone(), created_at: 2, message: Some("Check your messages".into()),
        };
        assert!(route.record_poke(incoming_poke()));
        assert!(!route.record_poke(incoming_poke()));
        let mut later_message = packet(None);
        later_message.reference.id = "later".into();
        later_message.created_at = Some(3);
        route.record(&later_message, DirectContent::decode("After".into()), true);
        assert!(route.record_poke(LoggedPoke { reference: sent.clone(), created_at: 4, message: None }));
        assert_eq!(route.last_message_at, Some(4));
        let saved = serde_json::to_string(&archive.routes).unwrap();
        archive.routes = serde_json::from_str(&saved).unwrap();
        archive.remember(other.clone(), "Contact".into());

        let timeline: Vec<_> = archive.timeline(&address).into_iter().map(|(_, entry)| entry.key()).collect();
        assert_eq!(timeline, [
            TimelineKey::Message(packet(None).reference), TimelineKey::Poke(received),
            TimelineKey::Message(later_message.reference), TimelineKey::Poke(sent),
        ]);
        assert_eq!(archive.route(&address).unwrap().pokes[0].message.as_deref(), Some("Check your messages"));
        assert!(archive.timeline(&other).is_empty());
    }

    #[test]
    fn routes_group_only_after_proof_and_leave_the_group_if_the_key_changes() {
        let first = Address {
            origin: korero_client::server_origin("one.example").unwrap(),
            server: "one".into(), owner: "owner".into(), peer: "peer".into(),
        };
        let second = Address {
            origin: korero_client::server_origin("two.example").unwrap(),
            server: "two".into(), ..first.clone()
        };
        let mut archive = Archive::default();
        for address in [&first, &second] {
            archive.remember(address.clone(), "Contact".into()).public_key = Some("key".into());
        }
        assert_eq!(archive.group(&first).len(), 1);
        archive.route_mut(&first).unwrap().proved = true;
        archive.route_mut(&second).unwrap().proved = true;
        assert_eq!(archive.group(&first).len(), 2);
        assert!(!archive.route_mut(&second).unwrap().check_key("new key", "code"));
        assert_eq!(archive.group(&first).len(), 1);
    }
}
