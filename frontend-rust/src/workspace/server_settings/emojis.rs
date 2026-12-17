use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{div, img, prelude::*, px, Context, Div, FontWeight, PathPromptOptions, RenderImage};
use korero_client::administration::{CustomEmoji, EmojiCatalog, EmojiKind};
use korero_client::{Error, Result};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::app::KoreroApp;
use crate::components::{Button, Select};
use crate::theme::{border, ui_gap};
use crate::ui;

use super::super::admin::panel;
use super::super::settings_support::{actions, SettingsScope};
use super::monitoring::bytes;
use super::{ServerEditor, ServerField};

const EMOJI_PATH: &str = "/api/v1/emojis";
const SERVER_FILE_LIMIT: u64 = 4 * 1_024 * 1_024;

#[derive(Default)]
pub(super) struct EmojiEditor {
    catalog: Option<Vec<CustomEmoji>>,
    catalog_updates: Option<BTreeMap<String, Option<CustomEmoji>>>,
    kind: EmojiKind,
    view: EmojiKind,
    file: Option<PathBuf>,
    picker: Option<Uuid>,
    renaming: Option<String>,
    deleting: Option<String>,
    preview: Option<(String, Arc<RenderImage>)>,
}

impl EmojiEditor {
    fn upsert(&mut self, item: CustomEmoji) {
        if let Some(updates) = &mut self.catalog_updates { updates.insert(item.id.clone(), Some(item.clone())); }
        let Some(catalog) = &mut self.catalog else { return };
        if let Some(existing) = catalog.iter_mut().find(|existing| existing.id == item.id) {
            *existing = item;
        } else {
            catalog.push(item);
        }
    }

    fn remove(&mut self, id: &str) {
        if let Some(updates) = &mut self.catalog_updates { updates.insert(id.to_owned(), None); }
        if let Some(catalog) = &mut self.catalog { catalog.retain(|item| item.id != id); }
        if self.renaming.as_deref() == Some(id) { self.renaming = None; }
        if self.deleting.as_deref() == Some(id) { self.deleting = None; }
        if self.preview.as_ref().is_some_and(|(preview, _)| preview == id) { self.preview = None; }
    }
}

fn valid_name(name: &str) -> bool {
    (2..=32).contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn suggest_name(path: &Path) -> String {
    let stem = path.file_stem().and_then(|name| name.to_str()).unwrap_or_default();
    let name = stem.chars().map(|ch| if ch.is_ascii_alphanumeric() { ch.to_ascii_lowercase() } else { '_' }).take(32).collect::<String>();
    let name = name.trim_matches('_');
    if valid_name(name) { name.to_owned() } else { String::new() }
}

fn read_upload(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut input = std::fs::File::open(path).map_err(|error| Error::Protocol(format!("The selected image could not be opened ({error}).")))?;
    let mut buffer = Vec::new();
    (&mut input).take(limit + 1).read_to_end(&mut buffer).map_err(|error| Error::Protocol(format!("The selected image could not be read ({error}).")))?;
    if buffer.len() as u64 > limit {
        return Err(Error::Protocol(format!("This image exceeds the {} upload limit.", bytes(limit))));
    }
    if !matches!(image::guess_format(&buffer), Ok(image::ImageFormat::Png | image::ImageFormat::Gif | image::ImageFormat::WebP)) {
        return Err(Error::Protocol("Choose a PNG, GIF or WebP image.".into()));
    }
    Ok(buffer)
}

impl KoreroApp {
    pub(super) fn load_emoji_catalog(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.server_editor.as_mut().filter(|editor| !editor.action.busy()) else { return };
        editor.emojis.catalog_updates = Some(BTreeMap::new());
        self.run_settings(SettingsScope::Server, |session, _| async move { Ok(session.get_json::<EmojiCatalog>(EMOJI_PATH).await) },
            |app, result, cx| {
                let state = &mut app.server_editor.as_mut().unwrap().emojis;
                let updates = state.catalog_updates.take().unwrap_or_default();
                match result {
                    Ok(catalog) => {
                        state.catalog = Some(catalog.custom_emojis);
                        for (id, item) in updates {
                            match item {
                                Some(item) => state.upsert(item),
                                None => state.remove(&id),
                            }
                        }
                    }
                    Err(error) => app.settings_error(SettingsScope::Server, error, cx),
                }
            }, cx);
    }

    pub(crate) fn sync_server_emojis(&mut self, event: &korero_client::Event, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.server_editor else { return };
        match event.kind.as_str() {
            "emoji.updated" => {
                if let Ok(emoji) = serde_json::from_value(event.payload.clone()) {
                    editor.emojis.upsert(emoji);
                    cx.notify();
                }
            }
            "emoji.deleted" => {
                if let Some(id) = event.payload["id"].as_str() {
                    editor.emojis.remove(id);
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    fn choose_emoji_file(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.server_editor else { return };
        if editor.emojis.picker.is_some() || editor.action.busy() { return; }
        let picker = Uuid::new_v4();
        editor.emojis.picker = Some(picker);
        let paths = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose an image".into()) });
        cx.spawn(async move |this, cx| {
            let file = match paths.await {
                Ok(Ok(paths)) => Ok(paths.and_then(|paths| paths.into_iter().next())),
                Ok(Err(error)) => Err(format!("Couldn’t open the file picker ({error}).")),
                Err(_) => Err("Couldn’t open the file picker.".into()),
            };
            let _ = this.update(cx, |app, cx| {
                let Some(editor) = app.server_editor.as_mut().filter(|editor| editor.emojis.picker == Some(picker)) else { return };
                editor.emojis.picker = None;
                match file {
                    Ok(Some(file)) => {
                        let suggestion = suggest_name(&file);
                        editor.emojis.file = Some(file);
                        editor.action.error = None;
                        if app.field_text(ServerField::EmojiName.into()).is_empty() {
                            app.set_field(ServerField::EmojiName.into(), suggestion);
                        }
                    }
                    Ok(None) => {}
                    Err(error) => editor.action.error = Some(error),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub(super) fn upload_emoji(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.server_editor else { return };
        let Some(file) = editor.emojis.file.clone() else { return };
        let name = self.field_text(ServerField::EmojiName.into()).trim().to_owned();
        if !valid_name(&name) {
            self.settings_error(SettingsScope::Server, "Use 2–32 lowercase letters, numbers or underscores for the name.", cx);
            return;
        }
        let kind = editor.emojis.kind;
        let limit = self.focused_live().and_then(|server| server.info.as_ref()?.custom_emoji_limits).map_or(SERVER_FILE_LIMIT, |limits| {
            if kind == EmojiKind::Emoji { limits.emoji_bytes } else { limits.sticker_bytes }
        }).min(SERVER_FILE_LIMIT);
        self.run_settings(SettingsScope::Server, move |session, _| async move {
            let contents = tokio::task::spawn_blocking(move || read_upload(&file, limit)).await.map_err(|error| Error::Protocol(error.to_string()))??;
            session.upload_custom_emoji(kind, &name, &contents).await
        }, |app, item, cx| {
            app.form.remove(&ServerField::EmojiName.into());
            let editor = app.server_editor.as_mut().unwrap();
            editor.emojis.file = None;
            editor.emojis.view = item.kind;
            if editor.emojis.catalog.is_none() {
                app.load_emoji_catalog(cx);
            } else {
                editor.emojis.upsert(item);
                editor.action.notice = Some("Image uploaded.".into());
            }
        }, cx);
    }

    pub(super) fn save_emoji_name(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.server_editor.as_ref().and_then(|editor| editor.emojis.renaming.clone()) else { return };
        let name = self.field_text(ServerField::EmojiRename.into()).trim().to_owned();
        if !valid_name(&name) {
            self.settings_error(SettingsScope::Server, "Use 2–32 lowercase letters, numbers or underscores for the name.", cx);
            return;
        }
        self.run_settings(SettingsScope::Server, move |session, generation| async move {
            let response = session.request_on(generation, "emoji.rename", json!({ "id": id, "name": name })).await?;
            serde_json::from_value(response).map_err(|error| Error::Protocol(format!("Couldn’t read the emoji update ({error}).")))
        }, |app, item, _| {
            let editor = app.server_editor.as_mut().unwrap();
            editor.emojis.upsert(item);
            editor.emojis.renaming = None;
            editor.action.notice = Some("Name saved.".into());
        }, cx);
    }

    fn delete_emoji(&mut self, id: String, cx: &mut Context<Self>) {
        self.run_settings(SettingsScope::Server, {
            let id = id.clone();
            move |session, generation| async move { session.request_on(generation, "emoji.delete", json!({ "id": id })).await }
        }, move |app, _: Value, _| {
            let editor = app.server_editor.as_mut().unwrap();
            editor.emojis.remove(&id);
            editor.action.notice = Some("Image deleted.".into());
        }, cx);
    }

    fn preview_server_emoji(&mut self, item: CustomEmoji, cx: &mut Context<Self>) {
        self.run_settings(SettingsScope::Server, move |session, _| async move {
            let bytes = session.custom_emoji_image(&item.id, item.size).await?;
            let image = super::super::artwork::bounded_image(&bytes, 512)
                .ok_or_else(|| Error::Protocol("Couldn’t decode the emoji image.".into()))?;
            Ok((item.id, image))
        }, |app, image, _| app.server_editor.as_mut().unwrap().emojis.preview = Some(image), cx);
    }

    pub(super) fn server_emojis(&self, editor: &ServerEditor, cx: &mut Context<Self>) -> Div {
        let state = &editor.emojis;
        let busy = editor.action.busy();
        let limit = self.focused_live().and_then(|server| server.info.as_ref()?.custom_emoji_limits);
        let kinds = [EmojiKind::Emoji, EmojiKind::Sticker];
        let filename = state.file.as_ref().and_then(|path| path.file_name()).map(|name| name.to_string_lossy().into_owned());
        let upload = panel("Upload an emoji or sticker", "Choose a PNG, GIF or WebP image.")
            .child(div().flex().flex_wrap().gap(px(8.))
                .child(ui::field("Image type", Select::new("emoji-upload-kind", ["Emoji", "Sticker"])
                    .selected(kinds.iter().position(|kind| *kind == state.kind)).disabled(busy)
                    .on_select(cx.listener(move |this, &index, _, cx| {
                        this.server_editor.as_mut().unwrap().emojis.kind = kinds[index];
                        cx.notify();
                    }))).w(px(130.)))
                .child(ui::field("Name", self.settings_input(ServerField::EmojiName.into(), "example_name", busy, cx)).flex_1().min_w(px(170.))))
            .when_some(limit, |body, limit| body.child(ui::hint_text(if state.kind == EmojiKind::Emoji {
                format!("Up to {} and {} × {} px", bytes(limit.emoji_bytes), limit.emoji_side, limit.emoji_side)
            } else {
                format!("Up to {} and {} × {} px", bytes(limit.sticker_bytes), limit.sticker_side, limit.sticker_side)
            })))
            .child(div().flex().flex_wrap().items_center().gap(px(8.))
                .child(Button::new("emoji-choose-file").label("Choose image").icon("image").disabled(busy || state.picker.is_some())
                    .on_click(cx.listener(|this, _, _, cx| this.choose_emoji_file(cx))))
                .children(filename.map(ui::hint_text))
                .when(state.file.is_some(), |row| row.child(Button::new("emoji-clear-file").label("Remove file").ghost().small().disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.server_editor.as_mut().unwrap().emojis.file = None;
                        cx.notify();
                    })))))
            .child(actions().child(Button::new("upload-emoji").primary().label("Upload").disabled(busy || state.picker.is_some() || state.file.is_none())
                .on_click(cx.listener(|this, _, _, cx| this.upload_emoji(cx)))));
        let mut items: Vec<_> = state.catalog.iter().flatten().filter(|item| item.kind == state.view).collect();
        items.sort_by(|a, b| a.name.cmp(&b.name));
        let library = panel("Emojis and stickers", "")
            .child(div().flex().flex_wrap().gap(px(8.)).children([(EmojiKind::Emoji, "Emojis"), (EmojiKind::Sticker, "Stickers")].map(|(kind, label)| {
                Button::new(format!("emoji-view-{label}")).label(label).selected(state.view == kind)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.server_editor.as_mut().unwrap().emojis.view = kind;
                        cx.notify();
                    }))
            })).child(Button::new("refresh-emoji-catalog").small().label("Refresh").disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.load_emoji_catalog(cx)))))
            .when_some(limit.zip(state.catalog.as_ref()), |body, (limit, catalog)| {
                let used = catalog.iter().fold(0_u64, |used, item| used.saturating_add(item.size));
                body.child(ui::hint_text(format!("{} of {} items · {} of {}", catalog.len(), limit.count, bytes(used), bytes(limit.storage_bytes))))
            })
            .when(state.catalog.is_some() && items.is_empty(), |body| body.child(ui::hint_text(if state.view == EmojiKind::Emoji { "No custom emojis yet." } else { "No stickers yet." })))
            .children(items.into_iter().map(|item| self.emoji_row(state, item, busy, cx)));
        div().flex().flex_col().gap(ui_gap()).child(upload).child(library)
    }

    fn emoji_row(&self, state: &EmojiEditor, item: &CustomEmoji, busy: bool, cx: &mut Context<Self>) -> Div {
        let id = &item.id;
        let label = if item.kind == EmojiKind::Emoji { format!(":{}:", item.name) } else { item.name.clone() };
        let detail = format!("{} · {} × {} px{}", bytes(item.size), item.width, item.height, if item.animated { " · Animated" } else { "" });
        let preview = state.preview.as_ref().filter(|(preview, _)| preview == id);
        let row = div().flex().flex_wrap().items_center().gap(px(8.)).pb(px(8.)).border_b_1().border_color(border())
            .children(preview.map(|(_, image)| img(image.clone()).size(px(if item.kind == EmojiKind::Emoji { 40. } else { 76. }))))
            .child(div().flex_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(label)).child(ui::hint_text(detail)));
        if state.renaming.as_ref() == Some(id) {
            return row.child(div().min_w(px(140.)).flex_1().child(self.settings_input(ServerField::EmojiRename.into(), "Name", busy, cx)))
                .child(actions()
                    .child(Button::new("cancel-emoji-rename").small().label("Cancel").disabled(busy).on_click(cx.listener(|this, _, _, cx| {
                        this.server_editor.as_mut().unwrap().emojis.renaming = None;
                        cx.notify();
                    })))
                    .child(Button::new("confirm-emoji-rename").small().primary().label("Save name").disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| this.save_emoji_name(cx)))));
        }
        let delete_id = id.clone();
        if state.deleting.as_ref() == Some(id) {
            return row.child(actions()
                .child(Button::new("cancel-emoji-delete").small().label("Cancel").disabled(busy).on_click(cx.listener(|this, _, _, cx| {
                    this.server_editor.as_mut().unwrap().emojis.deleting = None;
                    cx.notify();
                })))
                .child(Button::new("confirm-emoji-delete").small().destructive().label("Delete image").disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| this.delete_emoji(delete_id.clone(), cx)))));
        }
        let rename_id = id.clone();
        let name = item.name.clone();
        let item = item.clone();
        row.child(actions()
            .child(Button::new(format!("preview-emoji-{id}")).small().label(if preview.is_some() { "Hide preview" } else { "Preview" }).disabled(busy)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let state = &mut this.server_editor.as_mut().unwrap().emojis;
                    if state.preview.as_ref().is_some_and(|(id, _)| id == &item.id) {
                        state.preview = None;
                        cx.notify();
                    } else {
                        this.preview_server_emoji(item.clone(), cx);
                    }
                })))
            .child(Button::new(format!("rename-emoji-{id}")).small().label("Rename").disabled(busy).on_click(cx.listener(move |this, _, _, cx| {
                this.set_field(ServerField::EmojiRename.into(), name.clone());
                let state = &mut this.server_editor.as_mut().unwrap().emojis;
                state.deleting = None;
                state.renaming = Some(rename_id.clone());
                cx.notify();
            })))
            .child(Button::new(format!("delete-emoji-{id}")).small().label("Delete").disabled(busy).on_click(cx.listener(move |this, _, _, cx| {
                let state = &mut this.server_editor.as_mut().unwrap().emojis;
                state.renaming = None;
                state.deleting = Some(delete_id.clone());
                cx.notify();
            }))))
    }
}
