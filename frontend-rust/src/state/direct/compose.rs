//! Direct message composition. A retry reuses the exact packet and server until it is acknowledged.

use crate::i18n::{t, t_with};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{px, AppContext, ClipboardEntry, Context, Entity, FollowMode, ListAlignment, ListState, PathPromptOptions, Subscription};
use korero_client::chat::{DEFAULT_FILE_LIMIT, MAX_TEXT};
use korero_client::direct::crypto::{encrypt_attachment, DirectContent, MAX_ATTACHMENTS};
use korero_client::direct::{DirectMessage, DirectPacket, MessageRef};
use korero_client::Error;

use crate::app::{KoreroApp, Modal, RoomView, Route};
use crate::rich_text::{EditorEvent, RichDoc, RichEditor};
use crate::state::chat::{AttachmentRef, DraftFile};
use crate::state::runtime::{run, runtime};

use super::{Address, Entry, LoggedPoke, PokeRef, TimelineKey};

pub(crate) struct Composer {
    pub editor: Entity<RichEditor>,
    _events: Subscription,
    pub files: Vec<DraftFile>,
    pub sending: bool,
    pub list: ListState,
    pub rows: Vec<(Address, TimelineKey)>,
    pub limit: usize,
    pub editing: Option<(Address, Entry)>,
    original: Option<RichDoc>,
    retry: Option<(Address, Arc<Prepared>)>,
    typed_at: Option<Instant>,
}

struct Prepared {
    packet: DirectPacket,
    files: Vec<Vec<u8>>,
}

impl KoreroApp {
    pub(super) fn open_direct_composer(&mut self, cx: &mut Context<Self>) {
        self.close_emoji_picker(cx);
        self.chat.compose.timestamp = None;
        let editor = cx.new(|cx| {
            let mut editor = RichEditor::new(MAX_TEXT, cx);
            editor.set_placeholder(t("chat.composer.directPlaceholder"));
            editor
        });
        let events = cx.subscribe(&editor, |app, editor, event, cx| {
            if app.room_view == RoomView::LiveContact && app.route == Route::Workspace
                && app.direct.composer.as_ref().is_some_and(|composer| composer.editor == editor)
            {
                app.direct_editor_event(event, cx);
            }
        });
        let list = ListState::new(0, ListAlignment::Top, px(240.));
        list.set_follow_mode(FollowMode::Tail);
        self.direct.composer = Some(Composer {
            editor, _events: events, files: Vec::new(), sending: false, list, rows: Vec::new(), limit: 50,
            editing: None, original: None, retry: None, typed_at: None,
        });
    }

    fn direct_editor_event(&mut self, event: &EditorEvent, cx: &mut Context<Self>) {
        match event {
            EditorEvent::Changed => {
                if let Some(composer) = &mut self.direct.composer {
                    composer.retry = None;
                }
                self.send_direct_typing();
            }
            EditorEvent::Submit => self.send_direct(cx),
            EditorEvent::Cancel => self.cancel_direct_edit(cx),
            EditorEvent::PasteFiles(clipboard) => {
                let Some(limit) = self.direct_file_limit() else { return };
                for entry in clipboard.entries().into_iter().take(MAX_ATTACHMENTS) {
                    match entry {
                        ClipboardEntry::ExternalPaths(paths) => self.add_direct_paths(paths.paths().to_vec(), cx),
                        ClipboardEntry::Image(image) => self.add_direct_file_results([DraftFile::clipboard(image, limit)], cx),
                        _ => {}
                    }
                }
            }
            EditorEvent::Focus => {}
        }
        cx.notify();
    }

    fn send_direct_typing(&mut self) {
        if !self.checks.contains("chat.typing") { return }
        let Some(address) = self.direct.active.as_ref().and_then(|active| self.direct_destinations(active).into_iter().next()) else { return };
        if !self.peer_online(&address) { return }
        let Some(online) = self.direct_online(&address.origin) else { return };
        let Some(composer) = &mut self.direct.composer else { return };
        if composer.typed_at.is_some_and(|at| at.elapsed() < Duration::from_secs(3)) { return }
        composer.typed_at = Some(Instant::now());
        runtime().spawn(async move { let _ = online.rpc.typing(&address.peer).await; });
    }

    pub(crate) fn direct_file_limit(&self) -> Option<u64> {
        let composer = self.direct.composer.as_ref().filter(|composer| !composer.sending && composer.editing.is_none())?;
        if composer.files.len() >= MAX_ATTACHMENTS { return None }
        let active = self.direct.active.as_ref()?;
        let address = self.direct_destinations(active).into_iter().next()?;
        let snapshot = self.direct_snapshot(&address)?;
        snapshot.direct_messages.as_ref()?.can_attach_files.then_some(snapshot.max_attachment_bytes.unwrap_or(DEFAULT_FILE_LIMIT))
    }

    pub(crate) fn choose_direct_files(&mut self, cx: &mut Context<Self>) {
        if self.direct_file_limit().is_none() { return }
        let active = self.direct.active.clone();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true, directories: false, multiple: true, prompt: Some(t("native.state.direct.compose.attachEncryptedFiles").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picker.await else { return };
            let _ = this.update(cx, |app, cx| {
                if app.direct.active == active && app.room_view == RoomView::LiveContact {
                    app.add_direct_paths(paths, cx);
                }
            });
        }).detach();
    }

    pub(crate) fn add_direct_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(limit) = self.direct_file_limit() else { return };
        let active = self.direct.active.clone();
        let file_count = paths.len();
        let reading = cx.background_executor().spawn(async move {
            paths.into_iter().take(MAX_ATTACHMENTS).map(|path| DraftFile::picked(path, limit)).collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let files = reading.await;
            let _ = this.update(cx, |app, cx| {
                if app.direct.active == active && app.room_view == RoomView::LiveContact {
                    app.add_direct_file_results(files, cx);
                    if file_count > MAX_ATTACHMENTS {
                        app.direct.error = Some(t_with("chat.composer.tooManyFiles", &[("count", &MAX_ATTACHMENTS)]));
                    }
                }
            });
        }).detach();
    }

    fn add_direct_file_results(&mut self, files: impl IntoIterator<Item = Result<DraftFile, String>>, cx: &mut Context<Self>) {
        let Some(composer) = self.direct.composer.as_mut().filter(|room| !room.sending && room.editing.is_none()) else { return };
        self.direct.error = None;
        composer.retry = None;
        for file in files {
            match file {
                Ok(file) if composer.files.len() < MAX_ATTACHMENTS => composer.files.push(file),
                Ok(_) => self.direct.error = Some(t_with("chat.composer.tooManyFiles", &[("count", &MAX_ATTACHMENTS)])),
                Err(error) => self.direct.error = Some(error),
            }
        }
        cx.notify();
    }

    pub(crate) fn drop_direct_file(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(composer) = self.direct.composer.as_mut().filter(|room| !room.sending && index < room.files.len()) {
            composer.files.remove(index);
            composer.retry = None;
            cx.notify();
        }
    }

    pub(crate) fn direct_editable(&self, address: &Address, entry: &Entry) -> bool {
        address.owner == entry.reference.sender_id && self.route_can_send(address, self.peer_online(address))
            && !self.contact_blocked(address) && self.direct.composer.as_ref().is_some_and(|room| !room.sending)
    }

    pub(crate) fn direct_edit(&mut self, address: Address, entry: Entry, cx: &mut Context<Self>) {
        if !self.direct_editable(&address, &entry) || entry.content.sticker_id.is_some() { return }
        let Some(room) = &mut self.direct.composer else { return };
        if room.original.is_none() {
            room.original = Some(room.editor.read(cx).doc().clone());
        }
        let doc = entry.content.html.as_deref().map(|html| crate::rich_text::html::parse(html).doc)
            .filter(|doc| !doc.text().trim().is_empty()).unwrap_or_else(|| RichDoc::from_plain(&entry.content.text));
        room.editing = Some((address, entry));
        room.editor.update(cx, |editor, cx| editor.set_doc(doc, cx));
        cx.notify();
    }

    pub(crate) fn cancel_direct_edit(&mut self, cx: &mut Context<Self>) {
        let Some(room) = self.direct.composer.as_mut().filter(|room| !room.sending && room.editing.is_some()) else { return };
        room.editing = None;
        let doc = room.original.take().unwrap_or_default();
        room.editor.update(cx, |editor, cx| editor.set_doc(doc, cx));
        cx.notify();
    }

    pub(crate) fn direct_composer_enabled(&self, active: &Address) -> bool {
        if self.contact_blocked(active) { return false }
        let Some(room) = self.direct.composer.as_ref().filter(|room| !room.sending) else { return false };
        if let Some((address, _)) = room.editing.as_ref() {
            self.route_can_send(address, self.peer_online(address))
        } else if let Some((address, _)) = &room.retry {
            self.route_can_send(address, self.peer_online(address))
        } else {
            !self.direct_destinations(active).is_empty()
        }
    }

    pub(crate) fn send_direct(&mut self, cx: &mut Context<Self>) {
        let Some(active) = self.direct.active.clone() else { return };
        if !self.direct_composer_enabled(&active) { return }
        let Some(room) = &self.direct.composer else { return };
        let address = room.editing.as_ref().map(|(address, _)| address.clone())
            .or_else(|| room.retry.as_ref().map(|(address, _)| address.clone()))
            .or_else(|| self.direct_destinations(&active).into_iter().next());
        let Some(address) = address else { return };
        let Some(online) = self.direct_online(&address.origin) else { return };
        let Some(snapshot) = self.direct_snapshot(&address) else { return };
        let Some(policy) = &snapshot.direct_messages else { return };
        let Some(cached) = self.direct.routes.get(&address).and_then(|state| state.resolved.clone()) else { return };
        let max_bytes = policy.max_bytes;
        let file_limit = snapshot.max_attachment_bytes.unwrap_or(DEFAULT_FILE_LIMIT);
        let input = room.editor.read(cx).doc();
        let text = input.text().trim().to_owned();
        let html = (input.is_formatted() && !text.is_empty()).then(|| input.to_html());
        let edit = room.editing.as_ref().map(|(_, entry)| entry.clone());
        let attachments = edit.as_ref().map_or_else(Vec::new, |entry| entry.content.attachments.clone());
        let files = if edit.is_some() { Vec::new() } else { room.files.clone() };
        if text.is_empty() && files.is_empty() && attachments.is_empty() { return }
        if !files.is_empty() && !policy.can_attach_files {
            self.direct.error = Some(t("native.state.direct.compose.thisServerDoesntAllowDirect").into());
            cx.notify();
            return;
        }
        let editor = room.editor.clone();
        let retry = if edit.is_none() { room.retry.as_ref().map(|(_, packet)| packet.clone()) } else { None };
        self.direct.composer.as_mut().unwrap().sending = true;
        self.direct.error = None;
        let request = online.clone();
        let peer_id = address.peer.clone();
        cx.spawn(async move |this, cx| {
            let fresh = run(async move { request.resolve(&peer_id).await }).await;
            let checking = this.update(cx, |app, cx| {
                if !app.direct.composer.as_ref().is_some_and(|room| room.editor == editor) { return false }
                if !app.direct_current(&online) || app.contact_blocked(&address)
                    || !app.route_can_send(&address, app.peer_online(&address))
                {
                    app.direct.composer.as_mut().unwrap().sending = false;
                    app.direct.error = Some(t("native.state.direct.compose.thisDirectMessageRouteIs").into());
                    cx.notify();
                    return false;
                }
                let matched = match &fresh {
                    Ok(peer) => app.accept_direct_peer(&address, peer) && peer.peer.public_key == cached.peer.public_key,
                    Err(error) => {
                        app.direct.error = Some(error.to_string());
                        false
                    }
                };
                if !matched {
                    app.direct.composer.as_mut().unwrap().sending = false;
                    if app.direct.error.is_none() {
                        app.direct.error = Some(t("native.state.direct.compose.thisContactsIdentityChanged").into());
                    }
                    cx.notify();
                }
                matched
            }).unwrap_or(false);
            if !checking { return }
            let edit_id = edit.as_ref().map(|entry| entry.reference.id.clone());
            let preparing = if let Some(retry) = retry {
                Ok(retry)
            } else {
                let conversation = cached.conversation.clone();
                let edit_id = edit_id.clone();
                cx.background_executor().spawn(async move {
                    let mut content = DirectContent { text, html, sticker_id: None, attachments };
                    let mut sealed = Vec::new();
                    for file in files {
                        let file = file.read(file_limit)?;
                        let (descriptor, bytes) = encrypt_attachment(&file.name, &file.bytes).map_err(|error| error.to_string())?;
                        content.attachments.push(descriptor);
                        sealed.push(bytes);
                    }
                    let encoded = content.encode().map_err(|error| error.to_string())?;
                    if max_bytes > 0 && encoded.len() > max_bytes {
                        return Err(t_with("native.state.direct.compose.thisDirectMessageExceedsServers", &[("maxBytes", &max_bytes)]));
                    }
                    let packet = conversation.encrypt(&encoded, edit_id.as_deref()).map_err(|error| error.to_string())?;
                    Ok(Arc::new(Prepared { packet, files: sealed }))
                }).await
            };
            let prepared = match preparing {
                Ok(prepared) => prepared,
                Err(error) => {
                    let _ = this.update(cx, |app, cx| {
                        if let Some(room) = app.direct.composer.as_mut().filter(|room| room.editor == editor) {
                            room.sending = false;
                            app.direct.error = Some(error);
                            cx.notify();
                        }
                    });
                    return;
                }
            };
            let rpc = online.rpc.clone();
            let send = prepared.clone();
            let editing = edit_id.is_some();
            let result = run(async move {
                if editing {
                    rpc.edit(&send.packet).await
                } else {
                    let reply = rpc.send(&send.packet, &send.files).await?;
                    if reply.message_id != send.packet.id {
                        return Err(Error::Protocol(t("native.state.direct.compose.serverAcknowledgedDifferentMessage").into()));
                    }
                    Ok(())
                }
            }).await;
            let _ = this.update(cx, |app, cx| {
                if result.is_ok() && app.direct_current(&online) && !editing {
                    let packet = &prepared.packet;
                    let message = DirectMessage {
                        reference: MessageRef { id: packet.id.clone(), sender_id: address.owner.clone(), recipient_id: address.peer.clone() },
                        created_at: Some(korero_client::session::now_ms()), edited_at: None,
                        nonce: packet.nonce.clone(), ciphertext: packet.ciphertext.clone(), signature: packet.signature.clone(),
                    };
                    app.archive_direct_packets(&address, &cached, vec![message], true, cx);
                    app.poll_direct_proofs(cx);
                }
                let Some(room) = app.direct.composer.as_mut().filter(|room| room.editor == editor) else { return };
                room.sending = false;
                match result {
                    Ok(()) => {
                        if editing {
                            app.cancel_direct_edit(cx);
                        } else {
                            room.files.clear();
                            room.retry = None;
                            room.editor.update(cx, |editor, cx| editor.set_doc(RichDoc::default(), cx));
                            room.list.scroll_to_end();
                        }
                    }
                    Err(error) => {
                        if !editing && matches!(error, Error::Timeout | Error::Closed { .. } | Error::Network(_) | Error::Protocol(_)) {
                            room.retry = Some((address, prepared));
                        }
                        app.direct.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub(crate) fn confirm_direct_delete(&mut self, address: Address, entry: Entry, cx: &mut Context<Self>) {
        if self.direct_editable(&address, &entry) {
            self.direct.deleting = Some((address, entry.reference));
            self.open_modal(Modal::DeleteDirect, cx);
        }
    }

    pub(crate) fn delete_direct(&mut self, cx: &mut Context<Self>) {
        let Some((address, reference)) = self.direct.deleting.take() else { return };
        let Some(online) = self.direct_online(&address.origin) else { return };
        self.close_modal(cx);
        cx.spawn(async move |this, cx| {
            let (rpc, peer, id) = (online.rpc.clone(), address.peer.clone(), reference.id.clone());
            let result = run(async move { rpc.delete(&peer, &id).await }).await;
            let _ = this.update(cx, |app, cx| {
                if !app.direct_current(&online) { return }
                match result {
                    Ok(()) => {
                        if let Some(route) = app.direct.archive.route_mut(&address) {
                            route.remove(reference);
                            app.save_direct_archive();
                        }
                    }
                    Err(error) => app.direct.error = Some(error.to_string()),
                }
                cx.notify();
            });
        }).detach();
    }

    pub(crate) fn direct_attachment(&self, address: &Address, entry: &Entry, index: usize) -> Option<AttachmentRef> {
        let online = self.direct_online(&address.origin).filter(|online| online.address(&address.peer) == *address)?;
        let file = entry.content.attachments.get(index)?.clone();
        Some(AttachmentRef::direct(entry.reference.id.clone(), index, file, online.rpc))
    }

    pub(crate) fn sync_direct_rows(&mut self, address: &Address) -> bool {
        let Some(room) = &self.direct.composer else { return false };
        let entries = self.direct.archive.timeline(address);
        let more = entries.len() > room.limit;
        let start = entries.len().saturating_sub(room.limit);
        let rows: Vec<_> = entries[start..].iter().map(|(address, entry)| ((*address).clone(), entry.key())).collect();
        let room = self.direct.composer.as_mut().unwrap();
        if rows != room.rows {
            // Splice only the changed middle, so revealing older rows keeps the scroll position.
            let common = rows.iter().zip(&room.rows).take_while(|(a, b)| a == b).count();
            let tail = rows[common..].iter().rev().zip(room.rows[common..].iter().rev()).take_while(|(a, b)| a == b).count();
            room.list.splice(common..room.rows.len() - tail, rows.len() - common - tail);
            room.rows = rows;
        }
        more
    }

    pub(crate) fn direct_entry(&self, address: &Address, reference: &MessageRef) -> Option<&Entry> {
        self.direct.archive.route(address)?.messages.iter().find(|entry| entry.reference == *reference)
    }

    pub(crate) fn direct_poke(&self, address: &Address, reference: &PokeRef) -> Option<&LoggedPoke> {
        self.direct.archive.route(address)?.pokes.iter().find(|entry| entry.reference == *reference)
    }
}
