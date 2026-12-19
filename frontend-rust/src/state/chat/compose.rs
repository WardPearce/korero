//! The composer's extras from `ChatComposer.svelte`: stickers, `@mention` suggestions, the
//! timestamp picker and voice memos; and link previews under messages (`link-previews.ts`).

use crate::i18n::t;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, NaiveDate, TimeZone, Timelike};
use gpui::{Context, RenderImage};
use korero_client::chat::{LinkPreview, UploadFile};
use korero_client::{Origin, SessionHandle};

use super::decode_image;
use crate::state::runtime::run;
use crate::app::KoreroApp;
use crate::rich_text::{timestamps, Atom, MentionKind, SuggestionKey};

/// Suggestions shown under the caret at most (`mentionCandidates`' limit).
const MENTION_LIMIT: usize = 8;
const PREVIEWS_AT_ONCE: usize = 2;
const IMAGES_AT_ONCE: usize = 4;
const MAX_PREVIEWS: usize = 300;
const MAX_PREVIEW_IMAGES: usize = 120;
const IMAGE_RETRY: Duration = Duration::from_secs(30);
/// Preview images are drawn at most 448px wide.
const PREVIEW_IMAGE_SIDE: u32 = 896;

#[derive(Default)]
pub struct ComposeUi {
    pub sticker_picker: bool,
    pub timestamp: Option<TimestampDraft>,
    /// The highlighted suggestion.
    pub mention_index: usize,
    /// Where a suggestion list was closed with Escape; it stays closed for that `@`.
    pub mention_dismissed: Option<usize>,
    /// Messages whose previews were asked for while previews load only on request.
    pub shown_previews: HashSet<String>,
    pub previews: Previews,
    pub memo: memo::MemoUi,
}

/// The timestamp picker's date and time, in the reader's time zone.
#[derive(Clone)]
pub struct TimestampDraft {
    /// The first of the month the calendar shows.
    pub month: NaiveDate,
    pub date: NaiveDate,
    pub hour: u32,
    pub minute: u32,
    /// When the style buttons' relative times were computed.
    pub now: i64,
}

impl TimestampDraft {
    fn now() -> Self {
        let now = Local::now();
        let date = now.date_naive();
        Self { month: date.with_day(1).unwrap_or(date), date, hour: now.hour(), minute: now.minute(), now: now.timestamp() }
    }

    /// Unix seconds for the chosen local date and time.
    pub fn seconds(&self) -> Option<i64> {
        let time = self.date.and_hms_opt(self.hour, self.minute, 0)?;
        Local.from_local_datetime(&time).earliest().map(|time| time.timestamp())
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct MentionCandidate {
    pub kind: MentionKind,
    pub target: String,
    pub label: String,
}

/// The `@` query directly before the caret (`mentionQuery`): its text without the `@`, and
/// where the `@` is in `before`.
pub fn mention_query(before: &str) -> Option<(usize, &str)> {
    let at = before.rfind('@')?;
    let query = &before[at + 1..];
    let preceded = before[..at].chars().next_back().is_none_or(char::is_whitespace);
    (preceded && query.chars().count() <= 32 && !query.chars().any(|ch| ch.is_whitespace() || ch == '@')).then_some((at, query))
}

#[derive(Clone)]
pub enum PreviewState {
    Loading,
    Ready(Option<Arc<LinkPreview>>),
}

#[derive(Clone)]
pub enum ImageState {
    Loading,
    Ready(Arc<RenderImage>),
    Failed(Instant),
}

/// Link cards and their images, per server, with each kind of request queued under the
/// server's per-account concurrency limit (`PreviewRequests`).
#[derive(Default)]
pub struct Previews {
    cards: HashMap<PreviewKey, PreviewState>,
    card_order: VecDeque<PreviewKey>,
    images: HashMap<PreviewKey, ImageState>,
    image_order: VecDeque<PreviewKey>,
    /// Servers that turned link previews off; asked again after a restart.
    disabled: HashSet<Origin>,
    queued_cards: VecDeque<(PreviewKey, SessionHandle)>,
    queued_images: VecDeque<(PreviewKey, SessionHandle)>,
    active_cards: usize,
    active_images: usize,
}

type PreviewKey = (Origin, String);

impl KoreroApp {
    /// The candidates for the `@` query before the composer's caret, and the range they replace:
    /// the reader, online members, recent chat authors, then mentionable roles.
    pub(crate) fn chat_mention_candidates(&self, cx: &gpui::App) -> Option<(Range<usize>, Vec<MentionCandidate>)> {
        let room = self.chat.room.as_ref()?;
        if !self.chat_can_send() || room.sending {
            return None;
        }
        let composer = room.composer.read(cx);
        if !composer.caret_only() {
            return None;
        }
        let (caret, before) = composer.text_before_caret();
        let (at, query) = mention_query(before)?;
        let start = caret - before.len() + at;
        if self.chat.compose.mention_dismissed == Some(start) {
            return None;
        }
        let snapshot = self.focused_snapshot()?;
        let mut accounts: Vec<(String, String)> = vec![(snapshot.account.id.clone(), snapshot.account.display_name.clone())];
        for presence in &snapshot.presence {
            if !accounts.iter().any(|(id, _)| *id == presence.account_id) {
                accounts.push((presence.account_id.clone(), presence.display_name.clone()));
            }
        }
        for message in room.messages.iter().rev() {
            if let Some(name) = &message.sender_name {
                if !accounts.iter().any(|(id, _)| *id == message.sender_id) {
                    accounts.push((message.sender_id.clone(), name.clone()));
                }
            }
        }
        let roles: Vec<(String, String)> = match &snapshot.mentionable_roles {
            Some(ids) => ids.iter().filter_map(|id| snapshot.roles.iter().find(|role| role.id == *id).map(|role| (role.id.clone(), role.name.clone()))).collect(),
            None => snapshot.roles.iter().filter(|role| role.mentionable).map(|role| (role.id.clone(), role.name.clone())).collect(),
        };
        let needle = query.to_lowercase();
        let mut candidates: Vec<_> = accounts.into_iter().map(|(target, label)| MentionCandidate { kind: MentionKind::Account, target, label })
            .chain(roles.into_iter().map(|(target, label)| MentionCandidate { kind: MentionKind::Role, target, label }))
            .filter(|candidate| candidate.label.to_lowercase().contains(&needle))
            .collect();
        candidates.sort_by_key(|candidate| (!candidate.label.to_lowercase().starts_with(&needle), candidate.label.to_lowercase()));
        candidates.truncate(MENTION_LIMIT);
        (!candidates.is_empty()).then_some((start..caret, candidates))
    }

    /// Replaces the `@` query with the `index`th suggestion.
    pub(crate) fn pick_chat_mention(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        let Some((range, candidates)) = self.chat_mention_candidates(cx) else { return false };
        let Some(candidate) = candidates.get(index.min(candidates.len() - 1)).cloned() else { return false };
        let Some(room) = &self.chat.room else { return false };
        self.chat.compose.mention_index = 0;
        let text = format!("@{}", candidate.label);
        let atom = Atom::Mention { kind: candidate.kind, target: candidate.target, label: candidate.label };
        room.composer.update(cx, |composer, cx| composer.insert_atom(Some(range), &text, atom, " ", cx));
        true
    }

    /// Inserts a mention of someone at the caret, as when their name in a message is clicked.
    pub(crate) fn insert_chat_mention(&mut self, kind: MentionKind, target: String, label: String, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if !self.chat_can_send() {
            return;
        }
        let Some(room) = self.chat.room.as_ref().filter(|room| !room.sending) else { return };
        let composer = room.composer.clone();
        let before = composer.read(cx).text_before_caret().1.chars().next_back();
        let lead = if before.is_some_and(|ch| !ch.is_whitespace()) { " " } else { "" };
        composer.update(cx, |composer, cx| {
            if !lead.is_empty() {
                composer.insert_text(lead, cx);
            }
            composer.insert_atom(None, &format!("@{label}"), Atom::Mention { kind, target, label }, " ", cx);
        });
        self.focus_composer(window, cx);
    }

    pub(super) fn chat_suggestion_key(&mut self, serial: u64, key: &SuggestionKey, cx: &mut Context<Self>) {
        if !self.chat.room.as_ref().is_some_and(|room| room.serial == serial) {
            return;
        }
        let Some((_, candidates)) = self.chat_mention_candidates(cx) else { return };
        match key {
            SuggestionKey::Navigate(step) => {
                let count = candidates.len() as i32;
                let index = self.chat.compose.mention_index.min(candidates.len() - 1) as i32;
                self.chat.compose.mention_index = (index + step).rem_euclid(count) as usize;
                cx.notify();
            }
            SuggestionKey::Complete => {
                self.pick_chat_mention(self.chat.compose.mention_index, cx);
            }
        }
    }

    /// Picks the highlighted suggestion when the list is open; Enter does this instead of sending.
    pub(super) fn complete_chat_mention(&mut self, cx: &mut Context<Self>) -> bool {
        self.chat_mention_candidates(cx).is_some() && self.pick_chat_mention(self.chat.compose.mention_index, cx)
    }

    /// Closes the suggestion list for the current `@`, for Escape.
    pub(super) fn dismiss_chat_mention(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((range, _)) = self.chat_mention_candidates(cx) else { return false };
        self.chat.compose.mention_dismissed = Some(range.start);
        cx.notify();
        true
    }

    /// Sends a sticker on its own, straight away, answering the reply draft if there is one.
    pub(crate) fn send_chat_sticker(&mut self, sticker_id: String, cx: &mut Context<Self>) {
        self.chat.compose.sticker_picker = false;
        if !self.chat_can_send() {
            return;
        }
        let Some(room) = self.chat.room.as_mut().filter(|room| !room.sending && room.draft.edit.is_none()) else { return };
        room.sending = true;
        room.error = None;
        let reply = room.draft.reply.as_ref().map(|reply| reply.id.clone());
        let (serial, connection) = (room.serial, room.connection.clone());
        let send = run(async move { connection.send_sticker(&sticker_id, reply.as_deref()).await });
        cx.spawn(async move |this, cx| {
            let result = send.await;
            let _ = this.update(cx, |app, cx| {
                let Some(room) = app.chat.room.as_mut().filter(|room| room.serial == serial) else { return };
                room.sending = false;
                match result {
                    Ok(_) => {
                        room.draft.reply = None;
                        room.list.scroll_to_end();
                    }
                    Err(error) => room.error = Some(error.to_string()),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub(crate) fn toggle_timestamp_picker(&mut self, cx: &mut Context<Self>) {
        self.chat.compose.timestamp = match self.chat.compose.timestamp {
            Some(_) => None,
            None => Some(TimestampDraft::now()),
        };
        cx.notify();
    }

    pub(crate) fn edit_timestamp(&mut self, edit: impl FnOnce(&mut TimestampDraft), cx: &mut Context<Self>) {
        if let Some(draft) = &mut self.chat.compose.timestamp {
            edit(draft);
            cx.notify();
        }
    }

    pub(crate) fn reset_timestamp(&mut self, cx: &mut Context<Self>) {
        if self.chat.compose.timestamp.is_some() {
            self.chat.compose.timestamp = Some(TimestampDraft::now());
            cx.notify();
        }
    }

    /// Inserts the picked time as a `<t:…>` token, padded so it stays apart from the text around it.
    pub(crate) fn insert_timestamp(&mut self, style: char, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let Some(seconds) = self.chat.compose.timestamp.as_ref().and_then(TimestampDraft::seconds) else { return };
        self.chat.compose.timestamp = None;
        let Some(composer) = self.message_editor() else { return };
        let before = composer.read(cx).text_before_caret().1.chars().next_back();
        let text = timestamps::padded(&timestamps::token(seconds, style), before);
        composer.update(cx, |composer, cx| composer.insert_text(&text, cx));
        self.focus_composer(window, cx);
    }

    fn preview_session(&self, origin: &Origin) -> Option<SessionHandle> {
        let live = self.live.as_ref()?;
        let server = &live.servers[live.index_of(origin)?];
        server.snapshot()?;
        server.session.clone()
    }

    /// The link card for `url` on its server, starting its request when needed.
    /// `None` while loading or when there is nothing to show.
    pub(crate) fn link_preview(&mut self, origin: &Origin, url: &str, cx: &mut Context<Self>) -> Option<Arc<LinkPreview>> {
        let session = self.preview_session(origin)?;
        let previews = &mut self.chat.compose.previews;
        if previews.disabled.contains(origin) {
            return None;
        }
        let key = (origin.clone(), url.to_owned());
        match previews.cards.get(&key) {
            Some(PreviewState::Ready(preview)) => return preview.clone(),
            Some(PreviewState::Loading) => return None,
            None => {}
        }
        previews.cards.insert(key.clone(), PreviewState::Loading);
        previews.card_order.push_back(key.clone());
        while previews.card_order.len() > MAX_PREVIEWS {
            if let Some(old) = previews.card_order.pop_front() {
                previews.cards.remove(&old);
            }
        }
        previews.queued_cards.push_back((key, session));
        self.pump_previews(cx);
        None
    }

    /// The image at `url`, fetched through its server and decoded, starting the request
    /// when needed. `Err(())` when it can't be loaded.
    pub(crate) fn preview_image(&mut self, origin: &Origin, url: &str, cx: &mut Context<Self>) -> Result<Option<Arc<RenderImage>>, ()> {
        let session = self.preview_session(origin).ok_or(())?;
        let previews = &mut self.chat.compose.previews;
        let key = (origin.clone(), url.to_owned());
        match previews.images.get(&key) {
            Some(ImageState::Ready(image)) => return Ok(Some(image.clone())),
            Some(ImageState::Loading) => return Ok(None),
            Some(ImageState::Failed(at)) if at.elapsed() < IMAGE_RETRY => return Err(()),
            _ => {}
        }
        previews.images.insert(key.clone(), ImageState::Loading);
        previews.image_order.retain(|existing| *existing != key);
        previews.image_order.push_back(key.clone());
        let mut evicted = Vec::new();
        while previews.image_order.len() > MAX_PREVIEW_IMAGES {
            if let Some(old) = previews.image_order.pop_front() {
                if let Some(ImageState::Ready(image)) = previews.images.remove(&old) {
                    evicted.push(image);
                }
            }
        }
        for image in evicted {
            cx.drop_image(image, None);
        }
        previews.queued_images.push_back((key, session));
        self.pump_previews(cx);
        Ok(None)
    }

    /// Starts queued requests through the sessions that supplied the messages.
    fn pump_previews(&mut self, cx: &mut Context<Self>) {
        let previews = &mut self.chat.compose.previews;
        while previews.active_cards < PREVIEWS_AT_ONCE {
            let Some((key, session)) = previews.queued_cards.pop_front() else { break };
            if !previews.cards.contains_key(&key) || previews.disabled.contains(&key.0) { continue }
            previews.active_cards += 1;
            let url = key.1.clone();
            let request = run(async move { session.link_preview(&url).await });
            cx.spawn(async move |this, cx| {
                let result = request.await;
                let _ = this.update(cx, |app, cx| {
                    let previews = &mut app.chat.compose.previews;
                    previews.active_cards -= 1;
                    let preview = match result {
                        Ok(preview) => preview.map(Arc::new),
                        Err(korero_client::Error::Server { status: Some(404), .. }) => {
                            previews.disabled.insert(key.0.clone());
                            None
                        }
                        Err(_) => None,
                    };
                    if previews.cards.contains_key(&key) {
                        previews.cards.insert(key, PreviewState::Ready(preview));
                    }
                    app.pump_previews(cx);
                    cx.notify();
                });
            }).detach();
        }
        let previews = &mut self.chat.compose.previews;
        while previews.active_images < IMAGES_AT_ONCE {
            let Some((key, session)) = previews.queued_images.pop_front() else { break };
            if !previews.images.contains_key(&key) { continue }
            previews.active_images += 1;
            let url = key.1.clone();
            let request = run(async move {
                let bytes = session.link_preview_image(&url).await.map_err(|error| error.to_string())?;
                tokio::task::spawn_blocking(move || decode_image(&bytes, PREVIEW_IMAGE_SIDE, PREVIEW_IMAGE_SIDE)).await.map_err(|error| error.to_string())?
            });
            cx.spawn(async move |this, cx| {
                let result = request.await;
                let _ = this.update(cx, |app, cx| {
                    let previews = &mut app.chat.compose.previews;
                    previews.active_images -= 1;
                    if previews.images.contains_key(&key) {
                        previews.images.insert(key, match result {
                            Ok(image) => ImageState::Ready(image),
                            Err(_) => ImageState::Failed(Instant::now()),
                        });
                    } else if let Ok(image) = result {
                        cx.drop_image(image, None);
                    }
                    app.pump_previews(cx);
                    cx.notify();
                });
            }).detach();
        }
    }
}

pub mod memo {
    //! Voice memos (`VoiceMemoButton.svelte`, `voice-memo.ts`): hold the button to record, let
    //! go to send. Recorded as Ogg Opus with GStreamer from the default microphone.

    use std::time::{Duration, Instant};

    /// Presses shorter than this are taps, which explain how to record instead of sending.
    pub const TAP: Duration = Duration::from_millis(400);
    pub const MAX_LENGTH: Duration = Duration::from_secs(300);
    pub const BITS_PER_SECOND: u64 = 32_000;

    #[derive(Default)]
    pub struct MemoUi {
        #[cfg(feature = "video")]
        pub recording: Option<super::super::memo::Recording>,
        pub started: Option<Instant>,
        /// Counts presses, so a microphone that opens after its press ended is dropped.
        pub press: u64,
        /// Set while a finished memo is being encoded and sent.
        pub sending: bool,
        pub notice: Option<String>,
        pub(crate) _tick: Option<gpui::Task<()>>,
    }

    /// The longest memo that fits `max_bytes` at the recording bitrate, leaving room for the container.
    pub fn limit(max_bytes: u64) -> Duration {
        let millis = (max_bytes as f64 * 8. * 0.9 / BITS_PER_SECOND as f64 * 1000.) as u64;
        MAX_LENGTH.min(Duration::from_millis(millis))
    }

    /// `m:ss`.
    pub fn clock(elapsed: Duration) -> String {
        let seconds = elapsed.as_secs();
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }

    /// A memo's file name from its local recording time, such as `voice-memo-2026-12-02-090507.ogg`.
    pub fn name(at: chrono::DateTime<chrono::Local>) -> String {
        format!("voice-memo-{}.ogg", at.format("%Y-%m-%d-%H%M%S"))
    }
}

impl KoreroApp {
    /// Starts recording a voice memo while the button is held.
    pub(crate) fn start_voice_memo(&mut self, cx: &mut Context<Self>) {
        let limit = memo::limit(self.chat_file_limit());
        #[cfg(feature = "video")]
        let input = self.audio.input.clone();
        let memo = &mut self.chat.compose.memo;
        if memo.started.is_some() || memo.sending {
            return;
        }
        memo.notice = None;
        memo.press += 1;
        #[cfg(feature = "video")]
        {
            // Listing devices and opening one can take a moment; the press is timed from now.
            let press = memo.press;
            cx.spawn(async move |this, cx| {
                let opened = cx.background_executor().spawn(async move { super::memo::Recording::start(&input) }).await;
                let _ = this.update(cx, |app, cx| {
                    let memo = &mut app.chat.compose.memo;
                    if memo.press != press || memo.started.is_none() {
                        return; // Let go already; dropping the recording closes the microphone.
                    }
                    match opened {
                        Ok(recording) => memo.recording = Some(recording),
                        Err(error) => {
                            memo.started = None;
                            memo._tick = None;
                            memo.notice = Some(crate::i18n::t_with("native.state.chat.compose.couldntOpenMicrophone", &[("error", &error)]));
                        }
                    }
                    cx.notify();
                });
            }).detach();
        }
        memo.started = Some(Instant::now());
        memo._tick = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let Ok(done) = this.update(cx, |app, cx| {
                let Some(started) = app.chat.compose.memo.started else { return true };
                if started.elapsed() >= limit {
                    app.finish_voice_memo(false, cx);
                    return true;
                }
                cx.notify();
                false
            }) else { return };
            if done {
                return;
            }
        }));
        cx.notify();
    }

    /// Ends the recording: sends it, or discards it when `cancel` or it was only a tap.
    pub(crate) fn finish_voice_memo(&mut self, cancel: bool, cx: &mut Context<Self>) {
        let memo = &mut self.chat.compose.memo;
        let Some(started) = memo.started.take() else { return };
        memo._tick = None;
        #[cfg(feature = "video")]
        let recording = memo.recording.take();
        let tap = started.elapsed() < memo::TAP;
        if tap && !cancel {
            memo.notice = Some(t("native.state.chat.compose.holdButtonToRecordVoice").into());
        }
        cx.notify();
        #[cfg(feature = "video")]
        {
            let Some(recording) = recording else {
                if !cancel && !tap {
                    self.chat.compose.memo.notice = Some(t("native.state.chat.compose.microphoneWasStillOpeningHold").into());
                }
                return;
            };
            if cancel || tap {
                recording.cancel();
                return;
            }
            if !self.chat_can_attach() {
                self.chat.compose.memo.notice = Some(t("native.state.chat.compose.youCantAttachFilesIn").into());
                recording.cancel();
                return;
            }
            let Some(room) = self.chat.room.as_mut().filter(|room| room.draft.edit.is_none()) else {
                recording.cancel();
                return;
            };
            let (serial, connection) = (room.serial, room.connection.clone());
            let reply = room.draft.reply.as_ref().map(|reply| reply.id.clone());
            let name = memo::name(Local::now());
            let limit = self.chat_file_limit();
            self.chat.compose.memo.sending = true;
            let send = run(async move {
                let bytes = tokio::task::spawn_blocking(move || recording.finish()).await.map_err(|error| error.to_string())??;
                if bytes.len() as u64 > limit {
                    return Err(t("native.state.chat.compose.voiceMemoIsLargerThan").to_owned());
                }
                connection.send("", None, reply.as_deref(), None, vec![UploadFile { name, bytes }]).await.map_err(|error| error.to_string())
            });
            cx.spawn(async move |this, cx| {
                let result = send.await;
                let _ = this.update(cx, |app, cx| {
                    app.chat.compose.memo.sending = false;
                    match result {
                        Ok(_) => {
                            if let Some(room) = app.chat.room.as_mut().filter(|room| room.serial == serial) {
                                room.draft.reply = None;
                                room.list.scroll_to_end();
                            }
                        }
                        Err(error) => app.chat.compose.memo.notice = Some(crate::i18n::t_with("native.state.chat.compose.voiceMemoWasntSent", &[("error", &error)])),
                    }
                    cx.notify();
                });
            }).detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_mention_queries() {
        assert_eq!(mention_query("hi @an"), Some((3, "an")));
        assert_eq!(mention_query("@"), Some((0, "")));
        assert_eq!(mention_query("mail@an"), None);
        assert_eq!(mention_query("@an na"), None);
    }

    #[test]
    fn memo_limits() {
        assert_eq!(memo::limit(4 * 1024 * 1024), memo::MAX_LENGTH);
        assert!(memo::limit(100_000) < Duration::from_secs(30));
        assert_eq!(memo::clock(Duration::from_secs(75)), "1:15");
    }
}
