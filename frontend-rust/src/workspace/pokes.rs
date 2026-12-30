//! Pokes: the poke dialog, the incoming-poke banners and the sent/failed status toast
//! (`PokeDialog.svelte`, `PokeBanner.svelte` and `pokes.svelte.ts`).

use crate::i18n::{t, t_with};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui::{
    div, prelude::*, px, Animation, AnimationExt, AnyElement, Context, Div, FontWeight, SharedString, Task, Transformation,
};
use korero_client::{ErrorCode, Origin, Phase, Snapshot};
use serde_json::json;

use crate::app::{KoreroApp, Modal, RoomView, TextField};
use crate::components::{icon, Button, DialogActions, Field, IconButton};
use crate::data::CONTACTS;
use crate::state::direct::{Address, LoggedPoke, PokeRef};
use crate::state::notifications::preferences::MutedPoker;
use crate::state::runtime::run;
use crate::theme::{
    border, destructive, foreground, info, muted, muted_foreground, popover, radius_lg, shadow_floating, space, success,
    text_caption, text_small,
};
use crate::ui;

/// How long a banner stays up while the window is in front.
const VISIBLE: Duration = Duration::from_secs(20);
/// Time left after the pointer leaves a banner the user paused by hovering.
const RESUME: Duration = Duration::from_secs(6);
const STATUS: Duration = Duration::from_secs(3);
const MAX_INCOMING: usize = 4;
/// Servers that predate the retry hint refill one poke every ten seconds.
const FALLBACK_COOLDOWN: Duration = Duration::from_secs(10);
/// The message counter shows once the draft nears the server's limit.
const COUNTER_THRESHOLD: usize = 40;
/// Translation keys for the quick poke messages.
const PRESETS: [&str; 3] = ["pokes.dialog.presetJoinVoice", "pokes.dialog.presetCheckMessages", "pokes.dialog.presetGotMinute"];

/// Someone the user can poke right now.
#[derive(Clone)]
pub(crate) struct PokeTarget {
    origin: Origin,
    viewer: String,
    account: String,
    name: String,
}

impl PokeTarget {
    fn key(&self) -> String {
        format!("{}/{}", self.origin, self.account)
    }
}

/// One sender's pokes on one server, merged so repeated pokes stack instead of replacing each other.
pub(crate) struct IncomingPoke {
    /// `origin/senderId`
    key: String,
    origin: Origin,
    server_id: String,
    sender_id: String,
    sender_name: String,
    /// The newest message any of the merged pokes carried.
    message: Option<String>,
    count: u32,
    /// Arrived while the window was in the background, so it waits for the user instead of fading.
    away: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatusKind {
    Sent,
    Error,
}

struct PokeStatus {
    id: u64,
    kind: StatusKind,
    text: String,
}

struct PokeDialog {
    target: PokeTarget,
    max_length: usize,
    error: Option<String>,
}

#[derive(Default)]
pub(crate) struct Pokes {
    incoming: Vec<IncomingPoke>,
    timers: HashMap<String, Task<()>>,
    /// Per-origin time at which the server accepts pokes again.
    cooldowns: HashMap<Origin, Instant>,
    /// Redraws the countdowns once a second while any cooldown runs.
    clock: Option<Task<()>>,
    sending: HashSet<String>,
    status: Option<PokeStatus>,
    status_timer: Option<Task<()>>,
    status_id: u64,
    dialog: Option<PokeDialog>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PokeAvailability {
    Available,
    Offline,
    Unavailable,
}

/// Whether the snapshot's server lets the signed-in account poke `account` right now.
pub(crate) fn poke_availability(snapshot: &Snapshot, account: &str) -> PokeAvailability {
    let allowed = snapshot.poke_max_length.unwrap_or_default() > 0
        && account != snapshot.account.id
        && snapshot.can_send_direct()
        && snapshot.direct_messages.as_ref().is_some_and(|dm| !dm.blocked_accounts.iter().any(|id| id == account));
    if !allowed {
        PokeAvailability::Unavailable
    } else if snapshot.presence.iter().any(|peer| peer.account_id == account) {
        PokeAvailability::Available
    } else {
        PokeAvailability::Offline
    }
}

pub(crate) fn too_fast_message(seconds: u64) -> String {
    t_with("native.pokes.yourePokingTooFastTry", &[("seconds", &seconds), ("seconds2", &if seconds == 1 { "second" } else { "seconds" })])
}

pub(crate) fn poked_you(name: &str, count: u32) -> String {
    if count > 1 { t_with("pokes.pokedYou_other", &[("name", &name), ("count", &count)]) } else { t_with("pokes.pokedYou_one", &[("name", &name)]) }
}

/// The wait the server's rate-limit message names, as in "Try again in 4 seconds".
fn hinted_wait(reason: &str) -> Option<u64> {
    let lower = reason.to_lowercase();
    let rest = &lower[lower.find(t("native.pokes.tryAgainIn"))? + t("native.pokes.tryAgainIn").len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let rest = rest[digits.len()..].trim_start();
    rest.starts_with("second").then(|| digits.parse().ok()).flatten()
}

/// Removes the `CODE: ` prefix some transports put before a server's message.
fn readable(reason: &str) -> &str {
    match reason.split_once(": ") {
        Some((code, rest)) if !code.is_empty() && code.chars().all(|c| c.is_ascii_uppercase() || c == '_') => rest,
        _ => reason,
    }
}

impl KoreroApp {
    /// Who the user can poke on `origin` right now, or `None` when the server or recipient does not allow it.
    pub(crate) fn poke_target(&self, origin: &Origin, account: &str, name: &str) -> Option<PokeTarget> {
        if self.blocks_direct_peer(origin, account) { return None }
        let live = self.live.as_ref()?;
        let server = live.servers.iter().find(|server| &server.saved.origin == origin)?;
        server.view.as_ref().filter(|view| view.phase == Phase::Online)?;
        let snapshot = server.snapshot()?;
        (poke_availability(snapshot, account) == PokeAvailability::Available).then(|| PokeTarget {
            origin: origin.clone(),
            viewer: snapshot.connection_id.clone(),
            account: account.to_owned(),
            name: name.to_owned(),
        })
    }

    /// Seconds until `origin` accepts pokes again, or 0.
    pub(crate) fn poke_cooldown(&self, origin: &Origin) -> u64 {
        self.pokes.cooldowns.get(origin).map_or(0, |until| {
            let left = until.saturating_duration_since(Instant::now());
            left.as_millis().div_ceil(1000) as u64
        })
    }

    fn poke_sending(&self, origin: &Origin, account: &str) -> bool {
        self.pokes.sending.contains(&format!("{origin}/{account}"))
    }

    /// Opens the poke dialog for writing a message.
    pub(crate) fn show_poke_dialog(&mut self, target: PokeTarget, cx: &mut Context<Self>) {
        let Some(max_length) = self.live.as_ref()
            .and_then(|live| live.servers.iter().find(|server| server.saved.origin == target.origin))
            .and_then(|server| server.snapshot()?.poke_max_length)
            .filter(|max| *max > 0) else { return };
        self.set_field(TextField::PokeMessage, String::new());
        self.pokes.dialog = Some(PokeDialog { target, max_length, error: None });
        self.open_modal(Modal::Poke, cx);
        self.active_field = Some(TextField::PokeMessage);
        self.selected_all = None;
    }

    pub(crate) fn clear_poke_dialog(&mut self) {
        if self.pokes.dialog.take().is_some() {
            self.form.remove(&TextField::PokeMessage);
            if self.active_field == Some(TextField::PokeMessage) {
                self.active_field = None;
                self.selected_all = None;
            }
        }
    }

    /// The draft limit, in UTF-16 units as the server counts them.
    pub(crate) fn poke_max_length(&self) -> usize {
        self.pokes.dialog.as_ref().map_or(TextField::PokeMessage.max_len(), |dialog| dialog.max_length)
    }

    pub(crate) fn poke_dialog_dismissible(&self) -> bool {
        !self.pokes.dialog.as_ref().is_some_and(|dialog| self.poke_sending(&dialog.target.origin, &dialog.target.account))
    }

    /// Sends the dialog's draft, or one of its presets.
    pub(crate) fn submit_poke_dialog(&mut self, preset: Option<&str>, cx: &mut Context<Self>) {
        let Some(dialog) = &self.pokes.dialog else { return };
        let target = dialog.target.clone();
        let max = dialog.max_length;
        let message = match preset {
            Some(preset) => truncate_utf16(preset, max),
            None => self.field_text(TextField::PokeMessage),
        };
        self.send_poke(target, Some(message), true, cx);
    }

    /// Pokes without the message dialog. The outcome appears in the status toast.
    pub(crate) fn quick_poke(&mut self, target: PokeTarget, cx: &mut Context<Self>) {
        self.send_poke(target, None, false, cx);
    }

    fn send_poke(&mut self, target: PokeTarget, message: Option<String>, from_dialog: bool, cx: &mut Context<Self>) {
        let key = target.key();
        if self.pokes.sending.contains(&key) {
            return;
        }
        let wait = self.poke_cooldown(&target.origin);
        if wait > 0 {
            self.poke_failed(&target, too_fast_message(wait), from_dialog, cx);
            return;
        }
        let connection = self.live.as_ref().and_then(|live| {
            let server = &live.servers[live.index_of(&target.origin)?];
            let view = server.view.as_ref().filter(|view| view.phase == Phase::Online)?;
            let snapshot = server.snapshot().filter(|snapshot| snapshot.connection_id == target.viewer
                && poke_availability(snapshot, &target.account) == PokeAvailability::Available)?;
            let address = Address {
                origin: target.origin.clone(), server: server.saved.server_id.clone(),
                owner: snapshot.account.id.clone(), peer: target.account.clone(),
            };
            Some((server.session.clone()?, view.generation, address, live.identity.as_ref()?.public_key()))
        });
        let Some((session, generation, address, identity)) = connection else {
            self.poke_failed(&target, t_with("pokes.offline", &[("name", &target.name)]), from_dialog, cx);
            return;
        };
        let text = message.as_deref().map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned);
        let mut payload = json!({ "accountId": target.account });
        if let Some(text) = &text {
            payload["message"] = json!(text);
        }
        if let Some(dialog) = &mut self.pokes.dialog {
            dialog.error = None;
        }
        self.pokes.sending.insert(key.clone());
        let task = run(async move { session.request_on(generation, "direct.poke", payload).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                app.pokes.sending.remove(&key);
                match result {
                    Ok(_) => {
                        if app.live.as_ref().is_some_and(|live| {
                            live.identity.as_ref().is_some_and(|current| current.public_key() == identity)
                                && live.servers.iter().any(|server| server.saved.origin == address.origin && server.saved.server_id == address.server)
                        }) {
                            let poke = LoggedPoke {
                                reference: PokeRef { id: uuid::Uuid::new_v4().to_string(), sent: true },
                                created_at: korero_client::session::now_ms(), message: text,
                            };
                            app.record_direct_poke(address, target.name.clone(), poke, cx);
                        }
                        app.show_poke_status(StatusKind::Sent, t_with("pokes.sent", &[("name", &target.name)]), cx);
                        if from_dialog && app.modal == Some(Modal::Poke)
                            && app.pokes.dialog.as_ref().is_some_and(|dialog| dialog.target.key() == key) {
                            app.close_modal(cx);
                        }
                    }
                    Err(error) => {
                        let reason = error.to_string();
                        let reason = readable(&reason);
                        let hinted = hinted_wait(reason);
                        let lower = reason.to_lowercase();
                        let message = if hinted.is_some() || error.is_code(ErrorCode::RateLimited)
                            || lower.contains("too many requests") || lower.contains("rate limited") || lower.contains("ratelimited") {
                            let wait = hinted.map_or(FALLBACK_COOLDOWN, Duration::from_secs);
                            app.start_poke_cooldown(target.origin.clone(), wait, cx);
                            too_fast_message(app.poke_cooldown(&target.origin).max(1))
                        } else if lower.contains("offline") {
                            t_with("pokes.offline", &[("name", &target.name)])
                        } else {
                            reason.to_owned()
                        };
                        app.poke_failed(&target, message, from_dialog, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn poke_failed(&mut self, target: &PokeTarget, message: String, from_dialog: bool, cx: &mut Context<Self>) {
        if from_dialog {
            if let Some(dialog) = self.pokes.dialog.as_mut().filter(|dialog| dialog.target.key() == target.key()) {
                // A rate-limit failure starts a cooldown, which shows its own countdown instead.
                let cooling = self.pokes.cooldowns.get(&target.origin).is_some_and(|until| *until > Instant::now());
                dialog.error = (!cooling).then_some(message);
                cx.notify();
            }
        } else {
            self.show_poke_status(StatusKind::Error, t_with("pokes.sendFailed", &[("name", &target.name), ("reason", &message)]), cx);
        }
    }

    fn start_poke_cooldown(&mut self, origin: Origin, wait: Duration, cx: &mut Context<Self>) {
        self.pokes.cooldowns.insert(origin, Instant::now() + wait);
        if self.pokes.clock.is_some() {
            return;
        }
        let executor = cx.background_executor().clone();
        self.pokes.clock = Some(cx.spawn(async move |this, cx| loop {
            executor.timer(Duration::from_millis(500)).await;
            let running = this.update(cx, |app, cx| {
                let now = Instant::now();
                app.pokes.cooldowns.retain(|_, until| *until > now);
                cx.notify();
                if app.pokes.cooldowns.is_empty() {
                    app.pokes.clock = None;
                    false
                } else {
                    true
                }
            });
            if !running.unwrap_or(false) {
                break;
            }
        }));
    }

    fn show_poke_status(&mut self, kind: StatusKind, text: String, cx: &mut Context<Self>) {
        self.pokes.status_id += 1;
        let id = self.pokes.status_id;
        self.pokes.status = Some(PokeStatus { id, kind, text });
        let duration = if kind == StatusKind::Error { STATUS * 2 } else { STATUS };
        let timer = cx.background_executor().timer(duration);
        self.pokes.status_timer = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |app, cx| {
                if app.pokes.status.as_ref().is_some_and(|status| status.id == id) {
                    app.pokes.status = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// Adds a poke to the banners, merging it with earlier ones from the same sender. Returns how
    /// many pokes the banner now counts.
    pub(crate) fn receive_poke(
        &mut self, origin: &Origin, server_id: &str, sender_id: &str, sender_name: &str, message: Option<String>, away: bool,
        cx: &mut Context<Self>,
    ) -> u32 {
        let key = format!("{origin}/{sender_id}");
        let known = self.pokes.incoming.iter().position(|entry| entry.key == key).map(|index| self.pokes.incoming.remove(index));
        let entry = IncomingPoke {
            key: key.clone(),
            origin: origin.clone(),
            server_id: server_id.to_owned(),
            sender_id: sender_id.to_owned(),
            sender_name: sender_name.to_owned(),
            message: message.or_else(|| known.as_ref().and_then(|known| known.message.clone())),
            count: known.as_ref().map_or(0, |known| known.count) + 1,
            away: away || known.as_ref().is_some_and(|known| known.away),
        };
        let count = entry.count;
        let away = entry.away;
        self.pokes.incoming.push(entry);
        let excess = self.pokes.incoming.len().saturating_sub(MAX_INCOMING);
        self.pokes.incoming.drain(..excess);
        let incoming = &self.pokes.incoming;
        self.pokes.timers.retain(|key, _| incoming.iter().any(|entry| &entry.key == key));
        if away {
            self.pokes.timers.remove(&key);
        } else {
            self.schedule_poke_dismiss(key, VISIBLE, cx);
        }
        cx.notify();
        count
    }

    fn schedule_poke_dismiss(&mut self, key: String, duration: Duration, cx: &mut Context<Self>) {
        let timer = cx.background_executor().timer(duration);
        let dismiss = key.clone();
        self.pokes.timers.insert(key, cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |app, cx| app.dismiss_poke(&dismiss, cx));
        }));
    }

    pub(crate) fn dismiss_poke(&mut self, key: &str, cx: &mut Context<Self>) {
        self.pokes.timers.remove(key);
        self.pokes.incoming.retain(|entry| entry.key != key);
        cx.notify();
    }

    /// Pauses a banner's countdown while the user hovers it.
    fn hold_poke(&mut self, key: &str, held: bool, cx: &mut Context<Self>) {
        if !self.pokes.incoming.iter().any(|entry| entry.key == key && !entry.away) {
            return;
        }
        if held {
            self.pokes.timers.remove(key);
        } else {
            self.schedule_poke_dismiss(key.to_owned(), RESUME, cx);
        }
    }

    /// Clears every banner, as when poke notifications are turned off.
    pub(crate) fn dismiss_all_pokes(&mut self) {
        self.pokes.timers.clear();
        self.pokes.incoming.clear();
    }

    /// Clears every pending poke for a server that was removed.
    pub(crate) fn forget_pokes(&mut self, origin: &Origin) {
        let incoming = &mut self.pokes.incoming;
        incoming.retain(|entry| &entry.origin != origin);
        let incoming = &self.pokes.incoming;
        self.pokes.timers.retain(|key, _| incoming.iter().any(|entry| &entry.key == key));
        self.pokes.cooldowns.remove(origin);
    }

    pub(crate) fn pokes_muted(&self, server_id: &str, account: &str) -> bool {
        self.notifications.preferences.muted_pokers.iter().any(|entry| entry.server_id == server_id && entry.account_id == account)
    }

    pub(crate) fn mute_pokes(&mut self, peer: MutedPoker, cx: &mut Context<Self>) {
        let (server_id, account) = (peer.server_id.clone(), peer.account_id.clone());
        if !self.pokes_muted(&server_id, &account) {
            self.update_notifications(|prefs| prefs.muted_pokers.push(peer), cx);
        }
        let keys: Vec<_> = self.pokes.incoming.iter()
            .filter(|entry| entry.server_id == server_id && entry.sender_id == account)
            .map(|entry| entry.key.clone()).collect();
        for key in keys {
            self.dismiss_poke(&key, cx);
        }
    }

    pub(crate) fn unmute_pokes(&mut self, server_id: &str, account: &str, cx: &mut Context<Self>) {
        self.update_notifications(|prefs| prefs.muted_pokers.retain(|entry| entry.server_id != server_id || entry.account_id != account), cx);
    }

    fn poke_entry(&self, key: &str) -> Option<&IncomingPoke> {
        self.pokes.incoming.iter().find(|entry| entry.key == key)
    }

    fn poke_sender(&self, poke: &IncomingPoke) -> Option<PokeTarget> {
        self.poke_target(&poke.origin, &poke.sender_id, &poke.sender_name)
    }

    /// Match the preview sender to a demo conversation.
    fn poke_contact(&self, poke: &IncomingPoke) -> Option<usize> {
        CONTACTS.iter().position(|contact| contact.name == poke.sender_name && !contact.blocked)
    }

    fn reply_to_poke(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(poke) = self.poke_entry(key) else { return };
        if self.live.is_some() {
            let (origin, account, name) = (poke.origin.clone(), poke.sender_id.clone(), poke.sender_name.clone());
            self.open_direct_peer(&origin, &account, &name, cx);
        } else if let Some(contact) = self.poke_contact(poke) {
            self.show_room(RoomView::Contact(contact), cx);
        }
        self.dismiss_poke(key, cx);
    }

    fn poke_back(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(target) = self.poke_entry(key).and_then(|poke| self.poke_sender(poke)) {
            self.quick_poke(target, cx);
        }
    }

    /// The voice channel a poke's sender is in, when the user could join them there.
    fn poke_channel(&self, poke: &IncomingPoke) -> Option<(usize, String, String)> {
        if !crate::state::voice::AVAILABLE {
            return None;
        }
        let live = self.live.as_ref()?;
        let index = live.index_of(&poke.origin)?;
        let server = &live.servers[index];
        server.view.as_ref().filter(|view| view.phase == Phase::Online)?;
        let snapshot = server.snapshot()?;
        let channel = snapshot.channels.iter()
            .find(|channel| snapshot.members_in(&channel.id).iter().any(|member| member.account_id == poke.sender_id))?;
        (Some(channel.id.as_str()) != snapshot.channel_id.as_deref()).then(|| (index, channel.id.clone(), channel.name.clone()))
    }

    fn join_poke_channel(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some((server, channel_id, _)) = self.poke_entry(key).and_then(|poke| self.poke_channel(poke)) else { return };
        self.focus_server(server, cx);
        self.dismiss_poke(key, cx);
        let Some(index) = self.channels.iter().position(|channel| channel.remote_id.as_deref() == Some(channel_id.as_str())) else { return };
        self.selected_channel = index;
        self.show_room(RoomView::Chat, cx);
        // A password-protected channel asks for its password with the usual prompt.
        self.join_voice(index, None, cx);
    }

    /// The poke dialog (`PokeDialog.svelte`).
    pub(crate) fn poke_dialog(&self, cx: &mut Context<Self>) -> (Option<&'static str>, String, Option<String>, AnyElement) {
        let Some(dialog) = &self.pokes.dialog else { return (None, t("member.poke").into(), None, div().into_any_element()) };
        let target = &dialog.target;
        let sending = self.poke_sending(&target.origin, &target.account);
        let wait = self.poke_cooldown(&target.origin);
        let length = self.field_text(TextField::PokeMessage).encode_utf16().count();
        let remaining = dialog.max_length as isize - length as isize;
        let shown_error = if wait > 0 { Some(too_fast_message(wait)) } else { dialog.error.clone() };
        let presets = div().flex().flex_wrap().items_center().gap(px(6.))
            .children(PRESETS.iter().enumerate().map(|(index, key)| {
                let preset = t(key);
                Button::new(("poke-preset", index)).small().label(preset).disabled(sending || wait > 0)
                    .on_click(cx.listener(move |app, _, _, cx| app.submit_poke_dialog(Some(preset), cx)))
            }))
            .when(remaining <= COUNTER_THRESHOLD as isize, |row| row.child(
                div().ml_auto().text_size(text_caption())
                    .text_color(if remaining <= 0 { destructive() } else { muted_foreground() })
                    .child(format!("{length}/{}", dialog.max_length)),
            ));
        let submit = if sending { t("pokes.dialog.sending").to_owned() } else if wait > 0 { t_with("pokes.dialog.wait", &[("seconds", &wait)]) } else { t("pokes.dialog.send").to_owned() };
        let body = div().flex().flex_col().gap(space::LG)
            .child(Field::new(t("pokes.dialog.message"), self.settings_input(TextField::PokeMessage, "", sending, cx)))
            .child(presets)
            .children(shown_error.map(ui::form_error))
            .child(DialogActions::new()
                .child(Button::new("poke-cancel").label(t("common.cancel")).disabled(sending)
                    .on_click(cx.listener(|app, _, _, cx| app.close_modal(cx))))
                .child(Button::new("poke-send").primary().label(submit).disabled(sending || wait > 0)
                    .on_click(cx.listener(|app, _, _, cx| app.submit_poke_dialog(None, cx)))));
        (Some("bell-ring"), t_with("pokes.dialog.title", &[("name", &target.name)]), Some(t("pokes.dialog.description").into()), body.into_any_element())
    }

    /// The incoming-poke banners and the sent/failed toast (`PokeBanner.svelte`).
    pub(crate) fn poke_overlays(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut overlays = Vec::new();
        if !self.pokes.incoming.is_empty() {
            let show_server = self.live.as_ref().is_some_and(|live| live.servers.iter().filter(|server| server.session.is_some()).count() > 1);
            let cards = self.pokes.incoming.iter().rev().map(|poke| self.poke_card(poke, show_server, cx)).collect::<Vec<_>>();
            overlays.push(div().absolute().top(px(12.)).left(px(12.)).right(px(12.)).flex().justify_center()
                .child(div().flex().flex_col().gap(space::SM).w_full().max_w(px(448.)).children(cards))
                .into_any_element());
        }
        if let Some(status) = &self.pokes.status {
            let (name, color) = match status.kind {
                StatusKind::Sent => ("check", success()),
                StatusKind::Error => ("circle-alert", destructive()),
            };
            let toast = div().flex().items_center().gap(space::SM).max_w(px(448.)).px(px(12.)).py(px(8.))
                .rounded(radius_lg()).border_1().border_color(border()).bg(popover()).text_color(foreground())
                .text_size(text_small()).shadow(shadow_floating())
                .child(icon(name, 16., color))
                .child(div().min_w_0().child(status.text.clone()))
                .with_animation(("poke-status", status.id), Animation::new(Duration::from_millis(160)),
                    |toast, delta| toast.opacity(delta).mt(px(6. * (1. - delta))));
            overlays.push(div().absolute().bottom(px(80.)).left(px(12.)).right(px(12.)).flex().justify_center()
                .child(toast).into_any_element());
        }
        overlays
    }

    fn poke_card(&self, poke: &IncomingPoke, show_server: bool, cx: &mut Context<Self>) -> AnyElement {
        let key = SharedString::from(poke.key.clone());
        let server_name = self.live.as_ref()
            .and_then(|live| live.servers.iter().find(|server| server.saved.origin == poke.origin))
            .map_or_else(|| poke.origin.to_string(), |server| server.saved.name.clone());
        let action = |app_action: fn(&mut KoreroApp, &str, &mut Context<KoreroApp>)| {
            let key = key.clone();
            cx.listener(move |app: &mut KoreroApp, _: &gpui::ClickEvent, _, cx| app_action(app, &key, cx))
        };
        let mut actions = div().mt(space::SM).flex().flex_wrap().gap(px(6.));
        if self.live.is_some() || self.poke_contact(poke).is_some() {
            actions = actions.child(Button::new(SharedString::from(format!("poke-reply-{key}")))
                .small().primary().icon("message-circle").label(t("pokes.banner.reply")).on_click(action(Self::reply_to_poke)));
        }
        if self.poke_sender(poke).is_some() {
            let wait = self.poke_cooldown(&poke.origin);
            let sending = self.poke_sending(&poke.origin, &poke.sender_id);
            actions = actions.child(Button::new(SharedString::from(format!("poke-back-{key}"))).small().icon("bell-ring")
                .label(if wait > 0 { t_with("pokes.banner.pokeBackWait", &[("seconds", &wait)]) } else { t("pokes.banner.pokeBack").into() })
                .disabled(wait > 0 || sending)
                .when(wait > 0, |button| button.tooltip(t_with("pokes.banner.tryAgainIn", &[("seconds", &wait)])))
                .on_click(action(Self::poke_back)));
        }
        if let Some((_, _, channel)) = self.poke_channel(poke) {
            actions = actions.child(Button::new(SharedString::from(format!("poke-join-{key}"))).small().icon("phone-incoming")
                .label(t_with("pokes.banner.join", &[("channel", &channel)])).on_click(action(Self::join_poke_channel)));
        }
        if !poke.server_id.is_empty() {
            let peer = MutedPoker { server_id: poke.server_id.clone(), account_id: poke.sender_id.clone(), display_name: poke.sender_name.clone() };
            actions = actions.child(Button::new(SharedString::from(format!("poke-mute-{key}"))).small().ghost().icon("bell-off")
                .label(t("pokes.banner.mute")).tooltip(t_with("pokes.banner.muteHint", &[("name", &poke.sender_name)]))
                .on_click(cx.listener(move |app, _, _, cx| app.mute_pokes(peer.clone(), cx))));
        }
        let heading = div().flex().items_center().gap(px(6.)).text_size(text_small())
            .child(div().font_weight(FontWeight::BOLD).child(poked_you(&poke.sender_name, 1)))
            .when(poke.count > 1, |row| row.child(
                div().rounded_full().bg(muted()).px(px(6.)).text_size(text_caption()).text_color(muted_foreground())
                    .child(format!("×{}", poke.count)),
            ));
        let bell = icon("bell-ring", 20., info()).mt(px(2.))
            .with_animation(SharedString::from(format!("poke-bell-{key}")), Animation::new(Duration::from_millis(600)), |bell, delta| {
                // Swings 14°, −12°, 8°, −4° and settles, like the web banner's bell.
                let swing = [0., 14., -12., 8., -4., 0.];
                let position = delta * 5.;
                let step = (position.floor() as usize).min(4);
                let angle = swing[step] + (swing[step + 1] - swing[step]) * (position - step as f32);
                bell.with_transformation(Transformation::rotate(gpui::radians(angle.to_radians())))
            });
        let hover_key = key.clone();
        div().id(SharedString::from(format!("poke-card-{key}")))
            .flex().items_start().gap(px(12.)).p(px(12.))
            .rounded(radius_lg()).border_1().border_color(border()).bg(popover()).text_color(foreground()).shadow(shadow_floating())
            .occlude()
            .on_hover(cx.listener(move |app, hovered: &bool, _, cx| app.hold_poke(&hover_key, *hovered, cx)))
            .child(bell)
            .child(div().flex().flex_col().flex_1().min_w_0()
                .child(heading)
                .when(show_server, |column| column.child(div().text_size(text_caption()).text_color(muted_foreground()).child(server_name)))
                .when_some(poke.message.clone(), |column, message| column.child(div().mt(px(2.)).text_size(text_small()).child(message)))
                .child(actions))
            .child(IconButton::new(SharedString::from(format!("poke-dismiss-{key}")), "x").ghost()
                .tooltip(t_with("pokes.banner.dismiss", &[("name", &poke.sender_name)]))
                .on_click(action(Self::dismiss_poke)))
            .with_animation(SharedString::from(format!("poke-in-{key}")), Animation::new(Duration::from_millis(180)),
                |card, delta| card.opacity(delta).mt(px(-6. * (1. - delta))))
            .into_any_element()
    }

    pub(super) fn direct_poke_button(&self, address: &Address, name: &str, cx: &mut Context<Self>) -> Option<Button> {
        let snapshot = self.direct_snapshot(address)?;
        let state = poke_availability(snapshot, &address.peer);
        if state == PokeAvailability::Unavailable || self.contact_blocked(address) {
            return None;
        }
        let wait = self.poke_cooldown(&address.origin);
        let label = match state {
            PokeAvailability::Offline => t_with("native.pokes.isOfflineSoTheyCant", &[("name", &name)]),
            _ if wait > 0 => t_with("dm.conversation.pokeWait", &[("seconds", &wait)]),
            _ => t_with("pokes.dialog.title", &[("name", &name)]),
        };
        let target = self.poke_target(&address.origin, &address.peer, name);
        Some(IconButton::new("dm-poke", "bell-ring").tooltip(label).disabled(wait > 0 || target.is_none())
            .on_click(cx.listener(move |app, _, _, cx| {
                if let Some(target) = target.clone() {
                    app.show_poke_dialog(target, cx);
                }
            })))
    }

    /// The bell in a direct conversation's header (`ContactConversation.svelte`). Direct messages
    /// are still demo conversations, so the contact is matched to a member of the focused server by name.
    pub(crate) fn contact_poke_button(&self, name: &'static str, online: bool, blocked: bool, cx: &mut Context<Self>) -> Option<Div> {
        if blocked {
            return None;
        }
        let server = self.focused_live();
        let snapshot = server.and_then(|server| server.snapshot());
        let account = snapshot.and_then(|snapshot| snapshot.presence.iter().find(|peer| peer.display_name == name))
            .map(|peer| peer.account_id.clone());
        let state = match (snapshot, &account) {
            (Some(snapshot), Some(account)) => poke_availability(snapshot, account),
            // A demo contact with no matching member shows as the web client's offline contact does.
            _ if !online => PokeAvailability::Offline,
            // Demo mode shows the bell as the web demo does, with nobody behind it to poke.
            _ if self.live.is_none() => PokeAvailability::Available,
            _ => PokeAvailability::Unavailable,
        };
        if state == PokeAvailability::Unavailable {
            return None;
        }
        let origin = server.map(|server| server.saved.origin.clone());
        let wait = origin.as_ref().map_or(0, |origin| self.poke_cooldown(origin));
        let label = if state == PokeAvailability::Offline {
            t_with("dm.conversation.pokeOffline", &[("name", &name)])
        } else if wait > 0 {
            t_with("dm.conversation.pokeWait", &[("seconds", &wait)])
        } else {
            t_with("pokes.dialog.title", &[("name", &name)])
        };
        let target = origin.zip(account).and_then(|(origin, account)| self.poke_target(&origin, &account, name));
        let enabled = state == PokeAvailability::Available && wait == 0 && (target.is_some() || self.live.is_none());
        Some(div().child(IconButton::new("dm-poke", "bell-ring").tooltip(label).disabled(!enabled)
            .on_click(cx.listener(move |app, _, _, cx| {
                if let Some(target) = target.clone() {
                    app.show_poke_dialog(target, cx);
                }
            }))))
    }
}

impl KoreroApp {
    /// `--view pokes`: the poke dialog over two banners and a status toast, for screenshots.
    pub(crate) fn show_demo_pokes(&mut self) {
        let Ok(origin) = korero_client::server_origin("https://korero.example") else { return };
        let poke = |sender: &str, name: &str, message: Option<&str>, count| IncomingPoke {
            key: format!("{origin}/{sender}"), origin: origin.clone(), server_id: "demo".into(), sender_id: sender.into(),
            sender_name: name.into(), message: message.map(str::to_owned), count, away: true,
        };
        self.pokes.incoming = vec![poke("mere", "Mere Tūhoe", None, 1), poke("aroha", "Aroha Ngata", Some(t("pokes.dialog.presetGotMinute")), 3)];
        self.pokes.status = Some(PokeStatus { id: 1, kind: StatusKind::Sent, text: "Poked Aroha Ngata".into() });
        let target = PokeTarget { origin, viewer: "demo".into(), account: "aroha".into(), name: "Aroha Ngata".into() };
        self.pokes.dialog = Some(PokeDialog { target, max_length: 200, error: None });
        self.set_field(TextField::PokeMessage, "Are you coming to the stand-up? We're about to start in the main channel and need you for the demo, so please join when you can");
        self.modal = Some(Modal::Poke);
    }
}

fn truncate_utf16(text: &str, max: usize) -> String {
    let mut length = 0;
    text.chars().take_while(|c| {
        length += c.len_utf16();
        length <= max
    }).collect()
}

/// Trims a draft to the server's limit, counted in UTF-16 units as the web client's `maxlength` does.
pub(crate) fn clamp_poke_draft(text: &mut String, max: usize) {
    if text.encode_utf16().count() > max {
        *text = truncate_utf16(text, max);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_servers_retry_hint() {
        assert_eq!(hinted_wait("You're poking too fast. Try again in 4 seconds."), Some(4));
        assert_eq!(hinted_wait("RATE_LIMITED: Try again in 1 second."), Some(1));
        assert_eq!(hinted_wait("The recipient is offline."), None);
        assert_eq!(readable("RATE_LIMITED: Slow down"), "Slow down");
        assert_eq!(readable("Note: kept"), "Note: kept");
    }

    #[test]
    fn availability_follows_the_server_and_presence() {
        let snapshot: Snapshot = serde_json::from_value(json!({
            "connectionId": "mine",
            "account": { "id": "me", "displayName": "Me", "role": "member" },
            "channelId": null,
            "channels": [],
            "pokeMaxLength": 120,
            "directMessages": { "canSend": true, "blockedAccounts": ["blocked"] },
            "presence": [{ "accountId": "peer", "displayName": "Peer", "connections": 1 }]
        })).unwrap();
        assert!(poke_availability(&snapshot, "peer") == PokeAvailability::Available);
        assert!(poke_availability(&snapshot, "away") == PokeAvailability::Offline);
        assert!(poke_availability(&snapshot, "me") == PokeAvailability::Unavailable);
        assert!(poke_availability(&snapshot, "blocked") == PokeAvailability::Unavailable);
    }

    #[test]
    fn drafts_are_clamped_in_utf16_units() {
        let mut draft = "ab😀c".to_owned();
        clamp_poke_draft(&mut draft, 3);
        assert_eq!(draft, "ab");
    }
}
