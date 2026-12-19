//! File drafts, authenticated attachment downloads and the media viewer's lifetime.

use crate::i18n::{t, t_with};
use std::collections::{HashMap, VecDeque};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(feature = "video")]
use futures::StreamExt;
use gpui::{AppContext, ClipboardEntry, ClipboardItem, Context, PathPromptOptions, RenderImage, Task};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use korero_client::chat::{Attachment, ChatConnection, UploadFile, MAX_FILES};
use korero_client::direct::{crypto::DirectAttachment, DirectConnection};

use crate::app::{KoreroApp, Modal};
use crate::state::{picture, runtime::run};

#[cfg(feature = "video")]
use super::video::{self, Player, VideoState};

const MAX_PREVIEWS: usize = 40;
const PREVIEWS_IN_FLIGHT: usize = 3;
const INLINE_FILE_LIMIT: u64 = 24 * 1024 * 1024;

#[derive(Clone)]
pub struct DraftFile {
    pub name: String,
    pub size: u64,
    source: DraftSource,
}

#[derive(Clone)]
enum DraftSource {
    Picked(PathBuf),
    Clipboard(Arc<Vec<u8>>),
}

impl DraftFile {
    pub(crate) fn picked(path: PathBuf, limit: u64) -> Result<Self, String> {
        let name = path.file_name().and_then(|name| name.to_str())
            .ok_or_else(|| t("native.state.chat.media.thisFileDoesntHaveReadable").to_owned())?;
        let name = safe_filename(name);
        let info = path.metadata().map_err(|_| t_with("native.state.chat.media.couldntRead", &[("name", &name)]))?;
        if !info.is_file() {
            return Err(t_with("native.state.chat.media.isntRegularFile", &[("name", &name)]));
        }
        validate_size(&name, info.len(), limit)?;
        Ok(Self { name, size: info.len(), source: DraftSource::Picked(path) })
    }

    pub(crate) fn clipboard(image: &gpui::Image, limit: u64) -> Result<Self, String> {
        let name = format!("image.{}", image.format.extension());
        let size = image.bytes.len() as u64;
        validate_size(&name, size, limit)?;
        Ok(Self { name, size, source: DraftSource::Clipboard(Arc::new(image.bytes.clone())) })
    }

    pub(crate) fn read(&self, limit: u64) -> Result<UploadFile, String> {
        let failed = || t_with("native.state.chat.media.couldntRead", &[("name", &self.name)]);
        let bytes = match &self.source {
            DraftSource::Picked(path) => {
                let file = std::fs::File::open(path).map_err(|_| failed())?;
                let info = file.metadata().map_err(|_| failed())?;
                if !info.is_file() {
                    return Err(failed());
                }
                validate_size(&self.name, info.len(), limit)?;
                let mut bytes = Vec::new();
                file.take(limit.saturating_add(1)).read_to_end(&mut bytes).map_err(|_| failed())?;
                bytes
            }
            DraftSource::Clipboard(bytes) => bytes.as_ref().clone(),
        };
        validate_size(&self.name, bytes.len() as u64, limit)?;
        Ok(UploadFile { name: self.name.clone(), bytes })
    }
}

fn validate_size(name: &str, size: u64, limit: u64) -> Result<(), String> {
    if size == 0 {
        return Err(t_with("native.state.chat.media.isEmpty", &[("name", &name)]));
    }
    if size > limit {
        return Err(t_with("native.state.chat.media.exceedsServersMibLimit", &[("name", &name), ("_048_576", &format!("{:.1}", limit as f64 / 1_048_576.))]));
    }
    Ok(())
}

fn safe_filename(name: &str) -> String {
    let name: String = name.chars().map(|c| {
        if c.is_control() || matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*') { '_' } else { c }
    }).take(255).collect();
    let name = name.trim_matches([' ', '.']);
    if name.is_empty() { "attachment".into() } else { name.into() }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct AttachmentId {
    pub message_id: String,
    pub index: usize,
}

#[derive(Clone)]
pub struct AttachmentRef {
    pub id: AttachmentId,
    pub info: Attachment,
    direct: Option<(DirectConnection, DirectAttachment)>,
}

impl AttachmentRef {
    pub fn new(message_id: String, index: usize, info: Attachment) -> Self {
        Self { id: AttachmentId { message_id, index }, info, direct: None }
    }

    pub(crate) fn direct(message_id: String, index: usize, file: DirectAttachment, rpc: DirectConnection) -> Self {
        let info = Attachment { name: file.name.clone(), size: file.size };
        Self { id: AttachmentId { message_id, index }, info, direct: Some((rpc, file)) }
    }

    pub fn kind(&self) -> MediaKind {
        Path::new(&self.info.name).extension().and_then(|extension| extension.to_str()).map_or(MediaKind::File, |extension| {
            match extension.to_ascii_lowercase().as_str() {
                "png" | "jpg" | "jpeg" | "gif" | "webp" => MediaKind::Image,
                "mp4" | "m4v" | "webm" | "mov" | "ogv" | "mkv" => MediaKind::Video,
                "weba" | "ogg" | "oga" | "opus" | "m4a" | "mp3" | "wav" | "flac" => MediaKind::Audio,
                _ => MediaKind::File,
            }
        })
    }

    pub fn auto_preview(&self) -> bool {
        self.kind() == MediaKind::Image && self.info.size <= INLINE_FILE_LIMIT
    }

    pub(super) async fn download(&self, connection: Option<&ChatConnection>) -> Result<Vec<u8>, String> {
        let result = if let Some((rpc, file)) = &self.direct {
            rpc.download(&self.id.message_id, self.id.index, file).await
        } else {
            let connection = connection.ok_or(t("native.state.chat.media.connectToServerToDownload"))?;
            connection.download(&self.id.message_id, self.id.index, self.info.size).await
        };
        result.map_err(|error| error.to_string())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MediaKind { Image, Video, Audio, File }

#[derive(Clone)]
pub enum PreviewImage {
    Loading,
    Ready(Arc<RenderImage>),
    Failed,
}

#[derive(Default)]
pub(super) struct MediaCache {
    images: HashMap<AttachmentId, PreviewImage>,
    recent: VecDeque<AttachmentId>,
}

impl MediaCache {
    fn touch(&mut self, id: &AttachmentId) {
        self.recent.retain(|entry| entry != id);
        self.recent.push_back(id.clone());
    }

    fn remove(&mut self, id: &AttachmentId, cx: &mut Context<KoreroApp>) {
        if let Some(PreviewImage::Ready(image)) = self.images.remove(id) {
            cx.drop_image(image, None);
        }
        self.recent.retain(|entry| entry != id);
    }

    pub(super) fn remove_message(&mut self, id: &str, cx: &mut Context<KoreroApp>) {
        let keys: Vec<_> = self.recent.iter().filter(|key| key.message_id == id).cloned().collect();
        for key in keys {
            self.remove(&key, cx);
        }
    }

    pub(super) fn clear(&mut self, cx: &mut Context<KoreroApp>) {
        for (_, entry) in self.images.drain() {
            if let PreviewImage::Ready(image) = entry {
                cx.drop_image(image, None);
            }
        }
        self.recent.clear();
    }
}

pub(crate) fn decode_image(bytes: &[u8], max_width: u32, max_height: u32) -> Result<Arc<RenderImage>, String> {
    let mut image = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|error| error.to_string())?;
    if !matches!(image.format(), Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Gif)) {
        return Err(t("native.state.chat.media.thisFileIsntSupportedImage").into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    image.limits(limits);
    let mut decoder = image.into_decoder().map_err(|error| error.to_string())?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > 32_000_000 {
        return Err(t("native.state.chat.media.thisImageIsTooLarge").into());
    }
    let orientation = decoder.orientation().ok();
    let mut decoded = DynamicImage::from_decoder(decoder).map_err(|error| error.to_string())?;
    if let Some(orientation) = orientation {
        decoded.apply_orientation(orientation);
    }
    let scaled = if decoded.width() > max_width || decoded.height() > max_height {
        decoded.thumbnail(max_width, max_height)
    } else {
        decoded
    };
    Ok(picture::render_rgba(scaled.into_rgba8()))
}

/// An open attachment: an image or player in the media dialog, or a video or audio player
/// shown in its message (`inline`). Only one is open at a time, so starting another stops it.
pub struct Viewer {
    pub file: AttachmentRef,
    pub inline: bool,
    pub image: Option<Arc<RenderImage>>,
    pub error: Option<String>,
    pub save_error: Option<String>,
    pub loading: bool,
    #[cfg(feature = "video")]
    pub video: VideoState,
    #[cfg(feature = "video")]
    pub player: Option<Player>,
    _task: Task<()>,
}

/// What a message shows of its playing attachment.
pub struct InlineMedia {
    pub loading: bool,
    #[cfg_attr(not(feature = "video"), allow(dead_code))]
    pub error: Option<String>,
    #[cfg(feature = "video")]
    pub video: VideoState,
}

enum Opened {
    Image(Arc<RenderImage>),
    #[cfg(feature = "video")]
    Playback(tempfile::TempPath),
}

impl Viewer {
    fn new(file: AttachmentRef, connection: Option<ChatConnection>, inline: bool, cx: &mut Context<Self>) -> Self {
        let download = file.clone();
        let kind = file.kind();
        let prepared = run(async move {
            if kind != MediaKind::Image && !cfg!(feature = "video") {
                return Err(t("native.state.chat.media.thisBuildHasNoMedia").into());
            }
            let bytes = download.download(connection.as_ref()).await?;
            tokio::task::spawn_blocking(move || match kind {
                MediaKind::Image => decode_image(&bytes, 1920, 1440).map(Opened::Image),
                #[cfg(feature = "video")]
                MediaKind::Video | MediaKind::Audio => video::stage(&bytes).map(Opened::Playback).map_err(|error| error.to_string()),
                _ => Err(t("native.state.chat.media.thisFileHasNoPreview").into()),
            }).await.map_err(|error| error.to_string())?
        });
        let task = cx.spawn(async move |this, cx| {
            let result = prepared.await;
            let _ = this.update(cx, |viewer, cx| viewer.opened(result, cx));
        });
        Self {
            file, inline, image: None, error: None, save_error: None, loading: true,
            #[cfg(feature = "video")]
            video: VideoState::default(),
            #[cfg(feature = "video")]
            player: None,
            _task: task,
        }
    }

    fn opened(&mut self, result: Result<Opened, String>, cx: &mut Context<Self>) {
        self.loading = false;
        match result {
            Ok(Opened::Image(image)) => self.image = Some(image),
            Err(error) => self.error = Some(error),
            #[cfg(feature = "video")]
            Ok(Opened::Playback(path)) => match Player::open(path) {
                Ok((player, mut updates)) => {
                    self.video = player.state();
                    self.player = Some(player);
                    let updates_task = cx.spawn(async move |this, cx| {
                        while updates.next().await.is_some() {
                            if this.update(cx, |viewer, cx| {
                                let Some(player) = &viewer.player else { return };
                                let next = player.state();
                                if let Some(frame) = &viewer.video.frame {
                                    if !next.frame.as_ref().is_some_and(|next| Arc::ptr_eq(frame, next)) {
                                        cx.drop_image(frame.clone(), None);
                                    }
                                }
                                viewer.video = next;
                                cx.notify();
                            }).is_err() {
                                break;
                            }
                        }
                    });
                    self._task = updates_task;
                }
                Err(error) => self.error = Some(error.to_string()),
            },
        }
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self._task = Task::ready(());
        if let Some(image) = self.image.take() {
            cx.drop_image(image, None);
        }
        #[cfg(feature = "video")]
        {
            self.player = None;
            if let Some(frame) = self.video.frame.take() {
                cx.drop_image(frame, None);
            }
        }
    }
}

impl KoreroApp {
    pub(crate) fn choose_chat_files(&mut self, cx: &mut Context<Self>) {
        let Some(serial) = self.chat_attachment_target() else { return };
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true, directories: false, multiple: true, prompt: Some(t("native.state.chat.media.attachFiles").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picker.await else { return };
            let _ = this.update(cx, |app, cx| {
                if app.chat_attachment_target() == Some(serial) {
                    app.add_chat_paths(paths, cx);
                }
            });
        }).detach();
    }

    fn chat_attachment_target(&self) -> Option<u64> {
        self.chat.room.as_ref().filter(|room| !room.sending && room.draft.edit.is_none() && self.chat_can_attach())
            .map(|room| room.serial)
    }

    pub(crate) fn add_chat_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(serial) = self.chat_attachment_target() else { return };
        let limit = self.chat_file_limit();
        let truncated = paths.len() > MAX_FILES;
        let candidates = cx.background_executor().spawn(async move {
            paths.into_iter().take(MAX_FILES).map(|path| DraftFile::picked(path, limit)).collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let files = candidates.await;
            let _ = this.update(cx, |app, cx| {
                if app.chat_attachment_target() == Some(serial) {
                    app.add_draft_files(files, truncated, cx);
                }
            });
        }).detach();
    }

    pub(crate) fn paste_chat_files(&mut self, clipboard: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        let mut found = false;
        let limit = self.chat_file_limit();
        let mut files = Vec::new();
        for entry in clipboard.entries() {
            match entry {
                ClipboardEntry::ExternalPaths(paths) => {
                    found = true;
                    self.add_chat_paths(paths.paths().to_vec(), cx);
                }
                ClipboardEntry::Image(image) => {
                    found = true;
                    files.push(DraftFile::clipboard(image, limit));
                    if files.len() > MAX_FILES {
                        break;
                    }
                }
                _ => {}
            }
        }
        if found {
            if self.chat_attachment_target().is_none() {
                if let Some(room) = &mut self.chat.room {
                    room.error = Some(t("native.state.chat.media.fileAttachmentsAreUnavailableRight").into());
                    cx.notify();
                }
            } else if !files.is_empty() {
                self.add_draft_files(files, false, cx);
            }
        }
        found
    }

    fn add_draft_files(&mut self, files: Vec<Result<DraftFile, String>>, truncated: bool, cx: &mut Context<Self>) {
        let Some(room) = &mut self.chat.room else { return };
        room.error = truncated.then(|| t_with("chat.composer.tooManyFiles", &[("count", &MAX_FILES)]));
        for file in files {
            match file {
                Ok(file) if room.draft.files.len() < MAX_FILES => room.draft.files.push(file),
                Ok(_) => room.error = Some(t_with("chat.composer.tooManyFiles", &[("count", &MAX_FILES)])),
                Err(error) => room.error = Some(error),
            }
        }
        cx.notify();
    }

    pub(crate) fn attachment_preview(&mut self, attachment: &AttachmentRef, cx: &mut Context<Self>) -> Option<PreviewImage> {
        if !attachment.auto_preview() {
            return None;
        }
        let room = self.chat.room.as_mut()?;
        let cache = &mut room.media;
        if let Some(preview) = cache.images.get(&attachment.id).cloned() {
            cache.touch(&attachment.id);
            return Some(preview);
        }
        if cache.images.values().filter(|entry| matches!(entry, PreviewImage::Loading)).count() >= PREVIEWS_IN_FLIGHT {
            return Some(PreviewImage::Loading);
        }
        if cache.images.len() >= MAX_PREVIEWS {
            if let Some(oldest) = cache.recent.iter().find(|id| !matches!(cache.images.get(*id), Some(PreviewImage::Loading))).cloned() {
                cache.remove(&oldest, cx);
            }
        }
        cache.images.insert(attachment.id.clone(), PreviewImage::Loading);
        cache.touch(&attachment.id);
        let (serial, connection, attachment) = (room.serial, room.connection.clone(), attachment.clone());
        let id = attachment.id.clone();
        let preview = run(async move {
            let bytes = attachment.download(Some(&connection)).await.ok()?;
            tokio::task::spawn_blocking(move || decode_image(&bytes, 560, 360).ok()).await.ok().flatten()
        });
        cx.spawn(async move |this, cx| {
            let result = preview.await;
            let _ = this.update(cx, |app, cx| {
                let Some(room) = app.chat.room.as_mut().filter(|room| room.serial == serial) else { return };
                if let Some(entry) = room.media.images.get_mut(&id) {
                    *entry = result.map_or(PreviewImage::Failed, PreviewImage::Ready);
                }
                cx.notify();
            });
        }).detach();
        Some(PreviewImage::Loading)
    }

    pub(crate) fn open_chat_viewer(&mut self, file: AttachmentRef, cx: &mut Context<Self>) {
        if file.kind() == MediaKind::Image {
            return self.open_chat_lightbox(vec![super::lightbox::LightboxItem::Attachment(file)], 0, cx);
        }
        let connection = self.chat.room.as_ref().map(|room| room.connection.clone());
        if file.direct.is_none() && connection.is_none() { return }
        self.close_chat_viewer(cx);
        self.active_field = None;
        self.chat.viewer = Some(cx.new(|cx| Viewer::new(file, connection, false, cx)));
        self.open_modal(Modal::ChatMedia, cx);
    }

    /// Plays or pauses a video or audio attachment in its message, stopping any other.
    pub(crate) fn play_chat_media(&mut self, file: AttachmentRef, cx: &mut Context<Self>) {
        if let Some(viewer) = self.chat.viewer.as_ref().filter(|viewer| viewer.read(cx).inline && viewer.read(cx).file.id == file.id) {
            #[cfg(feature = "video")]
            if let Some(player) = &viewer.read(cx).player {
                player.control(video::Control::TogglePlayback);
            }
            let _ = viewer;
            return;
        }
        let connection = self.chat.room.as_ref().map(|room| room.connection.clone());
        if file.direct.is_none() && connection.is_none() { return }
        self.close_chat_viewer(cx);
        let viewer = cx.new(|cx| Viewer::new(file, connection, true, cx));
        // The message draws the player, so redraw as it plays.
        cx.observe(&viewer, |_, _, cx| cx.notify()).detach();
        self.chat.viewer = Some(viewer);
        cx.notify();
    }

    /// Sends a command to the inline player for `id`, if it is the open one.
    #[cfg(feature = "video")]
    pub(crate) fn control_chat_media(&mut self, id: &AttachmentId, control: video::Control, cx: &mut Context<Self>) {
        if let Some(player) = self.chat.viewer.as_ref().map(|viewer| viewer.read(cx))
            .filter(|viewer| viewer.inline && viewer.file.id == *id).and_then(|viewer| viewer.player.as_ref())
        {
            player.control(control);
        }
    }

    /// The open inline player's state, when it is playing `id`.
    pub(crate) fn inline_media(&self, id: &AttachmentId, cx: &gpui::App) -> Option<InlineMedia> {
        let viewer = self.chat.viewer.as_ref().map(|viewer| viewer.read(cx)).filter(|viewer| viewer.inline && viewer.file.id == *id)?;
        Some(InlineMedia {
            loading: viewer.loading,
            error: viewer.error.clone(),
            #[cfg(feature = "video")]
            video: viewer.video.clone(),
        })
    }

    pub(crate) fn close_chat_viewer(&mut self, cx: &mut Context<Self>) {
        if let Some(viewer) = self.chat.viewer.take() {
            viewer.update(cx, Viewer::close);
        }
        if self.modal == Some(Modal::ChatMedia) {
            self.modal = None;
        }
    }

    pub(crate) fn save_chat_attachment(&mut self, file: AttachmentRef, cx: &mut Context<Self>) {
        let channel = self.chat.room.as_ref().map(|room| (room.serial, room.connection.clone()));
        if file.direct.is_none() && channel.is_none() { return }
        let serial = channel.as_ref().map(|(serial, _)| *serial);
        let directory = std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir());
        let picker = cx.prompt_for_new_path(&directory, Some(&safe_filename(&file.info.name)));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = picker.await else { return };
            let id = file.id.clone();
            let result = run(async move {
                let bytes = file.download(channel.as_ref().map(|(_, connection)| connection)).await?;
                tokio::task::spawn_blocking(move || save_file(&path, &bytes)).await.map_err(|error| error.to_string())?
                    .map_err(|error| t_with("native.state.chat.media.couldntSaveAttachment", &[("error", &error)]))
            }).await;
            if let Err(error) = result {
                let _ = this.update(cx, |app, cx| {
                    if let Some(viewer) = app.chat.viewer.as_ref().filter(|viewer| viewer.read(cx).file.id == id) {
                        viewer.update(cx, |viewer, cx| {
                            viewer.save_error = Some(error);
                            cx.notify();
                        });
                    } else if let Some(room) = app.chat.room.as_mut().filter(|room| Some(room.serial) == serial) {
                        room.error = Some(error);
                        cx.notify();
                    } else if serial.is_none() {
                        app.direct.error = Some(error);
                        cx.notify();
                    }
                });
            }
        }).detach();
    }
}

fn save_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let directory = path.parent().filter(|directory| !directory.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(bytes)?;
    file.persist(path)?;
    Ok(())
}
