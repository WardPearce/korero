//! Device proofs for linking routes and user-confirmed safety codes for an individual route.

use crate::i18n::t;
use std::collections::HashSet;
use std::time::{Duration, Instant};

use gpui::Context;
use korero_client::direct::{crypto::{contact_nonce, ContactProofContext}, ContactProof};

use crate::app::{KoreroApp, Modal, TextField};
use crate::state::runtime::runtime;

use super::{Address, Online};

const PROOF_LIFETIME: Duration = Duration::from_secs(25);
const PEER_LOOKUPS: usize = 4;

pub(crate) fn code_matches(confirmation: &str, code: &str) -> bool {
    let normalized: String = confirmation.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    normalized.eq_ignore_ascii_case(code)
}

fn proof_context<'a>(origin: &'a str, address: &'a Address, nonce: &'a str, incoming: bool) -> ContactProofContext<'a> {
    let (requester_id, holder_id) = if incoming { (&address.peer, &address.owner) } else { (&address.owner, &address.peer) };
    ContactProofContext { origin, server_id: &address.server, requester_id, holder_id, nonce }
}

impl KoreroApp {
    pub(super) fn poll_direct_proofs(&mut self, cx: &mut Context<Self>) {
        let known_keys: HashSet<_> = self.direct.archive.routes.iter()
            .filter(|route| !route.key_changed && (route.proved || route.last_message_at.is_some() || route.safety_pin.is_some()))
            .filter_map(|route| route.public_key.clone()).collect();
        if known_keys.is_empty() {
            return;
        }
        let origins: Vec<_> = self.direct.connections.keys().cloned().collect();
        for origin in origins {
            let Some(online) = self.direct_online(&origin) else { continue };
            let Some(snapshot) = self.direct_snapshot(&online.address("")) else { continue };
            if !snapshot.direct_messages.as_ref().is_some_and(|dm| dm.contact_proof) || !snapshot.can_send_direct() {
                continue;
            }
            let addresses: Vec<_> = snapshot.presence.iter().filter(|p| p.account_id != online.owner)
                .map(|p| online.address(&p.account_id)).collect();
            let mut available = PEER_LOOKUPS.saturating_sub(self.direct.routes.iter()
                .filter(|(address, state)| address.origin == origin && state.resolving).count());
            for address in addresses {
                let route = self.direct.archive.route(&address);
                if route.is_some_and(|route| route.key_changed) || self.contact_blocked(&address) {
                    continue;
                }
                let state = self.direct.routes.entry(address.clone()).or_default();
                if state.verified_online || state.proof.as_ref().is_some_and(|(_, until)| *until > Instant::now()) {
                    continue;
                }
                if let Some(resolved) = &state.resolved {
                    if known_keys.contains(&resolved.peer.public_key) {
                        self.challenge_direct(&address, &online);
                    }
                } else if !state.resolving && available > 0 && state.peer_error.is_none() {
                    available -= 1;
                    self.resolve_direct(&address, cx);
                }
            }
        }
    }

    fn challenge_direct(&mut self, address: &Address, online: &Online) {
        let nonce = contact_nonce();
        self.direct.routes.entry(address.clone()).or_default().proof = Some((nonce.clone(), Instant::now() + PROOF_LIFETIME));
        let (rpc, peer) = (online.rpc.clone(), address.peer.clone());
        runtime().spawn(async move { let _ = rpc.challenge(&peer, &nonce).await; });
    }

    pub(super) fn receive_direct_proof(&mut self, online: Online, proof: ContactProof, cx: &mut Context<Self>) {
        let address = online.address(&proof.account_id);
        if address.owner == address.peer || !self.peer_online(&address) || self.contact_blocked(&address) {
            return;
        }
        let origin = address.origin.to_string();
        if let Some(signature) = proof.signature {
            let Some(state) = self.direct.routes.get_mut(&address) else { return };
            if !state.proof.as_ref().is_some_and(|(nonce, until)| nonce == &proof.nonce && *until > Instant::now()) {
                return;
            }
            let Some(resolved) = &state.resolved else { return };
            if !proof_context(&origin, &address, &proof.nonce, false).verify(&resolved.peer.public_key, &signature) {
                return;
            }
            state.proof = None;
            state.verified_online = true;
            let public_key = resolved.peer.public_key.clone();
            let display_name = resolved.peer.display_name.clone();
            let block = self.direct.archive.routes.iter().any(|route| {
                route.linked_key() == Some(&public_key) && (route.block == Some(true) || self.server_blocks(&route.address) == Some(true))
            });
            let route = self.direct.archive.remember(address.clone(), display_name);
            route.public_key = Some(public_key);
            route.proved = true;
            if block && route.block != Some(true) {
                route.block = Some(true);
                route.block_confirmed = false;
            }
            self.save_direct_archive();
            self.sync_direct_blocks(&online.origin, cx);
            cx.notify();
        } else {
            let Some(connection) = self.direct.connections.get_mut(&online.origin) else { return };
            let now = Instant::now();
            connection.answered.retain(|_, until| *until > now);
            if connection.answered.len() >= 128 || connection.answered.contains_key(&proof.nonce) {
                return;
            }
            let Ok(signature) = proof_context(&origin, &address, &proof.nonce, true).sign(&online.identity) else { return };
            connection.answered.insert(proof.nonce.clone(), now + PROOF_LIFETIME);
            runtime().spawn(async move { let _ = online.rpc.prove(&proof.nonce, &signature).await; });
        }
    }

    pub(crate) fn direct_peer_status(&self, address: &Address) -> Option<String> {
        if self.direct.archive.route(address).is_some_and(|route| route.key_changed) {
            return Some(t("native.state.direct.verification.thisContactsIdentityChangedMessages").into());
        }
        self.direct.routes.get(address).and_then(|state| state.peer_error.clone())
    }

    pub(crate) fn primary_direct_route(&self, address: &Address) -> Option<Address> {
        self.direct_destinations(address).into_iter().next().or_else(|| {
            self.direct_snapshot(address).map(|_| address.clone())
        })
    }

    pub(crate) fn show_direct_safety(&mut self, address: Address, cx: &mut Context<Self>) {
        self.resolve_direct(&address, cx);
        self.direct.safety_route = Some(address);
        self.direct.safety_error = None;
        self.set_field(TextField::SafetyCode, "");
        self.open_modal(Modal::SafetyCode, cx);
        self.active_field = Some(TextField::SafetyCode);
        self.selected_all = None;
    }

    pub(crate) fn direct_safety(&self, address: &Address) -> Option<(&str, bool)> {
        let route = self.direct.archive.route(address)?;
        let resolved = self.direct.routes.get(address)?.resolved.as_ref()?;
        let code = resolved.conversation.safety_code();
        (!route.key_changed).then_some((code, route.safety_pin.as_deref() == Some(code)))
    }

    pub(crate) fn verify_direct_safety(&mut self, cx: &mut Context<Self>) {
        let Some(address) = self.direct.safety_route.clone() else { return };
        let Some((code, false)) = self.direct_safety(&address) else { return };
        if !code_matches(&self.field_text(TextField::SafetyCode), code) {
            self.direct.safety_error = Some(t("native.state.direct.verification.codesDontMatchCheckCode").into());
            cx.notify();
            return;
        }
        let code = code.to_owned();
        let Some(resolved) = self.direct.routes.get(&address).and_then(|state| state.resolved.as_ref()) else { return };
        let Some(route) = self.direct.archive.route_mut(&address) else { return };
        let previous_key = route.public_key.replace(resolved.peer.public_key.clone());
        route.safety_pin = Some(code);
        if self.save_direct_archive() {
            self.direct.safety_error = None;
            self.set_field(TextField::SafetyCode, "");
            self.poll_direct_proofs(cx);
        } else {
            if let Some(route) = self.direct.archive.route_mut(&address) {
                route.safety_pin = None;
                route.public_key = previous_key;
            }
            self.direct.safety_error = self.direct.error.take();
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparing_a_safety_code_ignores_case_spaces_and_dashes() {
        assert!(code_matches(" abCD-ef12 \n", "abcdef12"));
        assert!(!code_matches("abcd-ef13", "abcdef12"));
    }
}
