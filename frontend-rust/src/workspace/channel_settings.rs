//! Live channel creation, editing and per-role overrides (`ChannelForm.svelte`).

use crate::i18n::{t, t_with};
use std::collections::{BTreeMap, HashSet};

use gpui::{div, prelude::*, px, Context, Div, IntoElement, SharedString};
use korero_client::administration::{channel_permissions_path, ChannelOverride, ChannelPermissions, ChannelSaved};
use korero_client::{Channel, Error, Result, ServerInfo, Snapshot};
use serde_json::{json, Map, Value};

use crate::app::{ChannelTab, KoreroApp, Modal, RoomView, TextField};
use crate::state::chat::EmojiTarget;
use crate::components::{Button, Checkbox, IconButton, Popover, Select, Side};
use crate::theme::{border, muted_foreground, text_small, ui_gap};
use crate::ui;

use super::admin::{panel, scroll_workspace};
use super::settings_support::{actions, bitrate_select, changed, image_url, number, SettingsAction, SettingsScope, PERMISSIONS, permission_label};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ChannelField {
    Name,
    Description,
    Capacity,
    Password,
    TalkPower,
    Emoji,
    Background,
}

impl ChannelField {
    pub fn max_len(self) -> usize {
        match self {
            Self::Name => 80,
            Self::Description => 1_000,
            Self::Capacity | Self::TalkPower => 4,
            Self::Password => 128,
            Self::Emoji => 16,
            Self::Background => 512,
        }
    }
}

impl From<ChannelField> for TextField {
    fn from(field: ChannelField) -> Self {
        Self::Channel(field)
    }
}

pub(crate) struct ChannelEditor {
    saved: Option<Channel>,
    parent: Option<String>,
    bitrate: Option<u32>,
    remove_password: bool,
    permissions: Option<PermissionEditor>,
    pub(super) action: SettingsAction,
}

impl ChannelEditor {
    pub(crate) fn channel_id(&self) -> Option<&str> {
        self.saved.as_ref().map(|channel| channel.id.as_str())
    }

    pub(crate) fn busy(&self) -> bool {
        self.action.busy()
    }
}

struct PermissionEditor {
    table: ChannelPermissions,
    selected: Option<String>,
    drafts: BTreeMap<(String, String), Option<bool>>,
}

impl PermissionEditor {
    fn new(table: ChannelPermissions) -> Self {
        const MEMBER: &str = "00000000-0000-4000-8000-000000000101";
        let selected = table.roles.iter().find(|role| role.id == MEMBER).or_else(|| table.roles.first()).map(|role| role.id.clone());
        Self { table, selected, drafts: BTreeMap::new() }
    }

    fn choose(&mut self, role: &str, permission: &str, value: Option<bool>) {
        let Some(grant) = self.table.roles.iter().find(|entry| entry.id == role).and_then(|entry| entry.permissions.get(permission)) else { return };
        let key = (role.to_owned(), permission.to_owned());
        if grant.allow == value {
            self.drafts.remove(&key);
        } else {
            self.drafts.insert(key, value);
        }
    }

    fn value(&self, role: &str, permission: &str, saved: Option<bool>) -> Option<bool> {
        self.drafts.get(&(role.to_owned(), permission.to_owned())).copied().unwrap_or(saved)
    }

    fn refresh(&mut self, table: ChannelPermissions) {
        let mut refreshed = Self::new(table);
        if self.selected.as_ref().is_some_and(|id| refreshed.table.roles.iter().any(|role| &role.id == id)) {
            refreshed.selected = self.selected.take();
        }
        for ((role, permission), value) in std::mem::take(&mut self.drafts) {
            if refreshed.table.editable.contains(&permission) {
                refreshed.choose(&role, &permission, value);
            }
        }
        *self = refreshed;
    }
}

#[derive(Default)]
struct ChannelControls {
    access: bool,
    parent: bool,
    bitrate: bool,
    talk_power: bool,
    emoji: bool,
    background: bool,
    permissions: bool,
}

impl ChannelControls {
    fn for_channel(channel: Option<&Channel>, snapshot: Option<&Snapshot>, info: Option<&ServerInfo>) -> Self {
        let access = channel.is_none_or(|channel| channel.can_set_password != Some(false));
        Self {
            access,
            parent: channel.and_then(|channel| channel.can_reparent).unwrap_or(access),
            bitrate: info.is_some_and(|info| info.channel_audio_quality) && channel.map_or_else(
                || snapshot.is_some_and(|snapshot| snapshot.has_permission("manageSettings")),
                |channel| channel.can_set_audio_bitrate == Some(true),
            ),
            talk_power: info.is_some_and(|info| info.talk_power),
            emoji: info.is_some_and(|info| info.channel_icons),
            background: info.is_some_and(|info| info.channel_backgrounds),
            permissions: channel.is_some_and(|channel| channel.can_manage_permissions == Some(true)),
        }
    }
}

impl KoreroApp {
    pub(crate) fn remote_channel(&self, index: usize) -> Option<&Channel> {
        let id = self.channels.get(index)?.remote_id.as_deref()?;
        self.focused_snapshot()?.channel(id)
    }

    pub(crate) fn can_create_channel(&self) -> bool {
        self.live.is_none() || self.focused_snapshot().is_some_and(|snapshot| snapshot.has_permission("createChannels"))
    }

    pub(crate) fn can_edit_channel(&self, index: usize) -> bool {
        self.live.is_none() || self.remote_channel(index).is_some_and(|channel| channel.can_edit == Some(true))
    }

    pub(crate) fn can_delete_channel(&self, index: usize) -> bool {
        if self.live.is_none() {
            return index > 0 && index < self.channels.len() && !self.channels.iter().any(|channel| channel.parent == Some(index));
        }
        self.remote_channel(index).is_some_and(|channel| channel.can_delete == Some(true))
    }

    pub(crate) fn clear_channel_editor(&mut self) {
        self.channel_editor = None;
        self.form.retain(|field, _| !matches!(field, TextField::Channel(_)));
        if matches!(self.active_field, Some(TextField::Channel(_))) {
            self.active_field = None;
            self.selected_all = None;
        }
    }

    pub(crate) fn open_create_channel(&mut self, cx: &mut Context<Self>) {
        if !self.can_create_channel() {
            return;
        }
        if matches!(self.room_view, RoomView::ChannelSettings(_)) {
            self.show_room(RoomView::Chat, cx);
        }
        if self.live.is_some() {
            self.init_channel_editor(None);
        }
        self.open_modal(Modal::CreateChannel, cx);
    }

    pub(crate) fn open_channel_settings(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.can_edit_channel(index) || self.room_view == RoomView::ChannelSettings(index) {
            return;
        }
        let channel = self.remote_channel(index).cloned();
        self.selected_channel = index;
        self.show_room(RoomView::ChannelSettings(index), cx);
        self.channel_tab = ChannelTab::Overview;
        if let Some(channel) = channel {
            self.init_channel_editor(Some(channel));
        }
    }

    fn init_channel_editor(&mut self, saved: Option<Channel>) {
        self.clear_channel_editor();
        if let Some(channel) = &saved {
            self.apply_channel_fields(channel);
        }
        self.channel_editor = Some(ChannelEditor {
            parent: saved.as_ref().and_then(|channel| channel.parent_id.clone()),
            bitrate: saved.as_ref().and_then(|channel| channel.audio_bitrate),
            saved,
            remove_password: false,
            permissions: None,
            action: SettingsAction::default(),
        });
    }

    fn apply_channel_fields(&mut self, channel: &Channel) {
        self.set_field(ChannelField::Name.into(), channel.name.clone());
        self.set_field(ChannelField::Description.into(), channel.description.clone());
        self.set_field(ChannelField::Capacity.into(), channel.capacity.map(|capacity| capacity.to_string()).unwrap_or_default());
        self.set_field(ChannelField::TalkPower.into(), channel.needed_talk_power.unwrap_or_default().to_string());
        self.set_field(ChannelField::Emoji.into(), channel.icon.clone().unwrap_or_default());
        self.set_field(ChannelField::Background.into(), channel.background_image_url.clone().unwrap_or_default());
        self.form.remove(&ChannelField::Password.into());
    }

    fn load_channel_permissions(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.channel_editor.as_ref().and_then(ChannelEditor::channel_id) else { return };
        let path = channel_permissions_path(id);
        self.run_settings(SettingsScope::Channel, move |session, _| async move { session.get_json(&path).await }, |app, table, _| {
            let editor = app.channel_editor.as_mut().unwrap();
            match &mut editor.permissions {
                Some(permissions) => permissions.refresh(table),
                None => editor.permissions = Some(PermissionEditor::new(table)),
            }
        }, cx);
    }

    fn channel_controls(&self, editor: &ChannelEditor) -> ChannelControls {
        let snapshot = self.focused_snapshot();
        let channel = editor.channel_id().and_then(|id| snapshot.and_then(|snapshot| snapshot.channel(id))).or(editor.saved.as_ref());
        ChannelControls::for_channel(channel, snapshot, self.focused_live().and_then(|server| server.info.as_ref()))
    }

    fn parent_options(&self, editing: Option<&str>) -> Vec<(Option<String>, SharedString)> {
        let mut options = vec![(None, t("channelForm.topLevel").into())];
        let Some(snapshot) = self.focused_snapshot() else { return options };
        let temporary: HashSet<_> = snapshot.channels.iter().filter(|channel| channel.temporary).map(|channel| channel.id.as_str()).collect();
        let mut depths = vec![None; self.channels.len()];
        let mut labels = HashSet::from([t("channelForm.topLevel").to_owned()]);
        for channel in &self.channels {
            let Some(remote) = channel.remote_id.as_ref() else { continue };
            if temporary.contains(remote.as_str()) || Some(remote.as_str()) == editing {
                continue;
            }
            let depth = match channel.parent {
                Some(parent) => {
                    let Some(parent_depth) = depths[parent] else { continue };
                    parent_depth + 1
                }
                None => 0,
            };
            depths[channel.id] = Some(depth);
            let mut label = channel.name.to_string();
            let mut suffix = 2;
            while !labels.insert(label.clone()) {
                label = format!("{} ({suffix})", channel.name);
                suffix += 1;
            }
            options.push((Some(remote.clone()), format!("{}{label}", "  ".repeat(depth)).into()));
        }
        options
    }

    fn channel_changes(&self, editor: &ChannelEditor, controls: &ChannelControls) -> Result<Map<String, Value>> {
        let saved = editor.saved.as_ref();
        let name = self.field_text(ChannelField::Name.into());
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Protocol(t("native.channelSettings.enterChannelName").into()));
        }
        let description = self.field_text(ChannelField::Description.into());
        let mut body = Map::new();
        changed(&mut body, "name", saved.map_or("", |channel| channel.name.as_str()), name);
        changed(&mut body, "description", saved.map_or("", |channel| channel.description.as_str()), description.as_str());
        if controls.parent {
            let original = saved.and_then(|channel| channel.parent_id.as_ref());
            if editor.parent.as_ref() != original && !self.parent_options(editor.channel_id()).iter().any(|(id, _)| id == &editor.parent) {
                return Err(Error::Protocol(t("native.channelSettings.chooseAvailableParentChannel").into()));
            }
            changed(&mut body, "parentId", original, editor.parent.as_ref());
        }
        if controls.access {
            let capacity = number(&self.field_text(ChannelField::Capacity.into()), t("channelForm.capacity"), 1..=1_024)?;
            changed(&mut body, "capacity", saved.and_then(|channel| channel.capacity).map(u64::from), capacity);
            let password = self.field_text(ChannelField::Password.into());
            if editor.remove_password {
                body.insert("password".into(), Value::Null);
            } else if !password.is_empty() {
                body.insert("password".into(), json!(password));
            }
        }
        if controls.talk_power {
            let power = number(&self.field_text(ChannelField::TalkPower.into()), t("channelForm.neededTalkPower"), 0..=1_000)?.unwrap_or(0);
            changed(&mut body, "neededTalkPower", saved.and_then(|channel| channel.needed_talk_power).map(u64::from).unwrap_or(0), power);
        }
        if controls.bitrate {
            changed(&mut body, "audioBitrate", saved.and_then(|channel| channel.audio_bitrate), editor.bitrate);
        }
        if controls.emoji {
            let emoji = self.field_text(ChannelField::Emoji.into());
            let emoji = emoji.trim();
            changed(&mut body, "icon", saved.and_then(|channel| channel.icon.as_deref()), (!emoji.is_empty()).then_some(emoji));
        }
        if controls.background {
            let url = self.field_text(ChannelField::Background.into());
            changed(&mut body, "backgroundImageUrl", saved.and_then(|channel| channel.background_image_url.as_deref()), image_url(&url)?);
        }
        Ok(body)
    }

    pub(crate) fn save_channel_settings(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.channel_editor else { return };
        if editor.action.busy() {
            return;
        }
        let id = editor.channel_id().map(str::to_owned);
        let online = self.focused_snapshot().is_some();
        let allowed = id.as_deref().map_or_else(|| self.can_create_channel(), |id| {
            self.focused_snapshot().and_then(|snapshot| snapshot.channel(id)).is_some_and(|channel| channel.can_edit == Some(true))
        });
        if !online || !allowed {
            let message = if online { t("native.channelSettings.youNoLongerHavePermission") } else { t("channelForm.reconnect") };
            self.settings_error(SettingsScope::Channel, message, cx);
            return;
        }
        let controls = self.channel_controls(editor);
        let mut body = match self.channel_changes(editor, &controls) {
            Ok(body) => body,
            Err(error) => return self.settings_error(SettingsScope::Channel, error, cx),
        };
        let updates = !body.is_empty();
        if let Some(id) = &id {
            body.insert("channelId".into(), json!(id));
        }
        let overrides: Vec<_> = editor.permissions.as_ref().filter(|_| controls.permissions).into_iter().flat_map(|permissions| {
            permissions.drafts.iter().map(|((role, permission), &allow)| ChannelOverride { role: role.clone(), permission: permission.clone(), allow })
        }).collect();
        let creating = id.is_none();
        let permission_path = id.as_deref().filter(|_| !overrides.is_empty()).map(channel_permissions_path);

        self.run_settings(SettingsScope::Channel, move |session, generation| async move {
            let saved = if updates {
                let kind = if creating { "channel.create" } else { "channel.edit" };
                let result = session.request_on(generation, kind, Value::Object(body)).await?;
                let saved: ChannelSaved = serde_json::from_value(result).map_err(|error| Error::Protocol(t_with("native.channelSettings.couldntReadChannelUpdate", &[("error", &error)])))?;
                saved.state.channel(&saved.channel_id).cloned()
            } else {
                None
            };
            let mut refreshed = None;
            let mut problem = None;
            if let Some(path) = permission_path {
                let result = session.patch_json::<ChannelPermissions>(&path, &json!({ "changes": overrides })).await;
                if let Err(error) = result {
                    // The server authorizes overrides in order. Reload to keep only changes it still needs.
                    refreshed = session.get_json(&path).await.ok();
                    problem = Some(error);
                }
            }
            Ok((saved, refreshed, problem))
        }, move |app, (saved, refreshed, problem), cx| {
            if let Some(error) = problem {
                if let Some(saved) = &saved {
                    app.apply_channel_fields(saved);
                }
                let editor = app.channel_editor.as_mut().unwrap();
                if let Some(saved) = saved {
                    editor.parent.clone_from(&saved.parent_id);
                    editor.bitrate = saved.audio_bitrate;
                    editor.saved = Some(saved);
                    editor.remove_password = false;
                }
                if let (Some(permissions), Some(table)) = (&mut editor.permissions, refreshed) {
                    permissions.refresh(table);
                }
                app.settings_error(SettingsScope::Channel, error, cx);
            } else if creating {
                app.close_modal(cx);
            } else {
                app.show_room(RoomView::Chat, cx);
            }
        }, cx);
    }

    pub(crate) fn open_delete_channel(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.can_delete_channel(index) {
            self.channel_delete = SettingsAction::default();
            self.open_modal(Modal::DeleteChannel(index), cx);
        }
    }

    pub(crate) fn delete_channel(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::DeleteChannel(index)) = self.modal else { return };
        if !self.can_delete_channel(index) {
            return;
        }
        if self.live.is_none() {
            self.channels.remove(index);
            let reindex = |id: usize| match id.cmp(&index) {
                std::cmp::Ordering::Less => Some(id),
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(id - 1),
            };
            for (id, channel) in self.channels.iter_mut().enumerate() {
                channel.id = id;
                channel.parent = channel.parent.and_then(reindex);
            }
            self.selected_channel = reindex(self.selected_channel).unwrap_or(0);
            self.voice_channel = self.voice_channel.and_then(reindex);
            self.collapsed = self.collapsed.iter().copied().filter_map(reindex).collect();
            if let RoomView::ChannelSettings(id) = self.room_view {
                self.room_view = reindex(id).map_or(RoomView::Chat, RoomView::ChannelSettings);
            }
            self.close_modal(cx);
            return;
        }
        let Some(channel) = self.remote_channel(index).filter(|channel| channel.can_delete == Some(true)) else { return };
        let id = channel.id.clone();
        self.run_settings(SettingsScope::DeleteChannel, move |session, generation| async move {
            session.request_on(generation, "channel.delete", json!({ "channelId": id })).await
        }, |app, _, cx| app.close_modal(cx), cx);
    }

    pub(crate) fn live_channel_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = self.channel_editor.as_ref();
        let title = editor.and_then(|editor| editor.saved.as_ref()).map(|channel| channel.name.as_str());
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(ui::workspace_header()
                .child(ui::heading_icon("settings-2"))
                .child(ui::header_title(title, t("native.channelSettings.channelSettings")))
                .child(IconButton::new("channel-close", "x").tooltip(t("native.channelSettings.backToChat"))
                    .disabled(editor.is_some_and(|editor| editor.action.busy()))
                    .on_click(cx.listener(|this, _, _, cx| this.show_room(RoomView::Chat, cx)))))
            .child(scroll_workspace("channel-form").child(self.live_channel_form(false, cx)))
    }

    pub(crate) fn live_channel_form(&self, create: bool, cx: &mut Context<Self>) -> Div {
        let Some(editor) = &self.channel_editor else { return div() };
        let controls = self.channel_controls(editor);
        let busy = editor.action.busy();
        let offline = self.focused_snapshot().is_none();
        let disabled = busy || offline;
        let channel_tab = if controls.permissions { self.channel_tab } else { ChannelTab::Overview };
        let content = match channel_tab {
            ChannelTab::Overview => self.channel_overview(editor, &controls, disabled, cx),
            ChannelTab::Roles => self.channel_permissions(editor, disabled, cx),
        };
        let can_delete = editor.channel_id().and_then(|id| self.focused_snapshot()?.channel(id)).is_some_and(|channel| channel.can_delete == Some(true));
        div()
            .flex()
            .flex_col()
            .gap(ui_gap())
            .when(controls.permissions, |form| form.child(div().flex().gap(px(8.)).children([
                (ChannelTab::Overview, t("channelForm.overview")), (ChannelTab::Roles, t("channelForm.roles")),
            ].map(|(tab, label)| {
                Button::new(format!("channel-tab-{label}")).label(label).selected(channel_tab == tab).disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.channel_tab = tab;
                        if tab == ChannelTab::Roles && this.channel_editor.as_ref().is_some_and(|editor| editor.permissions.is_none()) {
                            this.load_channel_permissions(cx);
                        }
                        cx.notify();
                    }))
            }))))
            .children(editor.action.feedback())
            .when(offline, |form| form.child(ui::hint_text(t("channelForm.reconnect"))))
            .child(content)
            .child(actions()
                .when(can_delete, |row| row.child(Button::new("channel-delete").destructive().icon("trash-2").label(t("native.channelSettings.deleteChannel")).disabled(disabled)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let RoomView::ChannelSettings(index) = this.room_view {
                            this.open_delete_channel(index, cx);
                        }
                    }))))
                .child(Button::new("channel-save").primary().label(if busy { t("native.channelSettings.working") } else if create { t("channelForm.create") } else { t("common.saveChanges") })
                    .disabled(disabled || self.field_text(ChannelField::Name.into()).trim().is_empty())
                    .on_click(cx.listener(|this, _, _, cx| this.save_channel_settings(cx)))))
    }

    fn channel_overview(&self, editor: &ChannelEditor, controls: &ChannelControls, disabled: bool, cx: &mut Context<Self>) -> Div {
        let protected = editor.saved.as_ref().is_some_and(|channel| channel.password_required);
        let name = self.settings_input(ChannelField::Name.into(), "", disabled, cx);
        let description = self.settings_textarea(ChannelField::Description.into(), t("common.optional"), disabled, cx);
        div()
            .flex()
            .flex_col()
            .gap(ui_gap())
            .child(ui::field(t("channelForm.name"), name))
            .child(ui::field(t("channelForm.description"), description))
            .when(controls.parent, |form| {
                let options = self.parent_options(editor.channel_id());
                let selected = options.iter().position(|(id, _)| id == &editor.parent);
                let mut select = Select::new("channel-parent", options.iter().map(|(_, label)| label.clone()))
                    .selected(selected)
                    .disabled(disabled);
                if selected.is_none() {
                    select = select.value(t("channelForm.parentUnavailable"));
                }
                form.child(ui::field(t("channelForm.parent"), select.on_select(cx.listener(move |this, &index: &usize, _, cx| {
                    if let Some(editor) = &mut this.channel_editor {
                        editor.parent.clone_from(&options[index].0);
                        cx.notify();
                    }
                }))))
            })
            .when(controls.access, |form| {
                form.child(ui::field(t("channelForm.capacity"), self.settings_input(ChannelField::Capacity.into(), t("channelForm.serverDefault"), disabled, cx)))
                    .child(ui::field(if protected { t("channelForm.newPassword") } else { t("channelForm.password") }, self.settings_input(
                        ChannelField::Password.into(), if protected { t("channelForm.keepPassword") } else { t("common.optional") },
                        disabled || editor.remove_password, cx,
                    )))
                    .when(protected, |form| form.child(Checkbox::new("remove-channel-password", t("channelForm.removePassword"), editor.remove_password)
                        .disabled(disabled).on_toggle(cx.listener(|this, &checked, _, cx| {
                            if let Some(editor) = &mut this.channel_editor {
                                editor.remove_password = checked;
                                if checked {
                                    this.form.remove(&ChannelField::Password.into());
                                }
                                cx.notify();
                            }
                        }))))
            })
            .when(controls.talk_power, |form| form
                .child(ui::field(t("channelForm.neededTalkPower"), self.settings_input(ChannelField::TalkPower.into(), "0", disabled, cx)))
                .child(ui::hint_text(t("native.channelSettings.membersNeedAtLeastThis"))))
            .when(controls.bitrate, |form| form.child(ui::field(t("channelForm.bitrate"), bitrate_select(
                "channel-bitrate", t("channelForm.serverDefault"), self.focused_snapshot().and_then(|snapshot| snapshot.target_audio_bitrate),
                editor.saved.as_ref().and_then(|channel| channel.audio_bitrate), editor.bitrate, disabled,
                |app, bitrate| {
                    if let Some(editor) = &mut app.channel_editor {
                        editor.bitrate = bitrate;
                    }
                }, cx,
            ))))
            .when(controls.emoji, |form| form.child(self.channel_emoji(disabled, cx)))
            .when(controls.background, |form| form
                .child(ui::field(t("channelForm.background"), self.settings_input(ChannelField::Background.into(), "https://example.com/channel.jpg", disabled, cx)))
                .when(editor.saved.is_some(), |form| form.child(ui::hint_text(t("channelForm.backgroundClear")))))
    }

    fn channel_emoji(&self, disabled: bool, cx: &mut Context<Self>) -> Div {
        let emoji = self.field_text(ChannelField::Emoji.into());
        let picking = self.chat.emoji_picker == Some(EmojiTarget::ChannelIcon);
        let app = cx.weak_entity();
        let trigger = Button::new("choose-channel-emoji").selected(picking).disabled(disabled)
            .map(|button| if emoji.is_empty() {
                button.label(t("native.channelSettings.chooseEmoji")).icon("smile")
            } else {
                button.tooltip(t("native.channelSettings.changeEmoji")).child(ui::emoji(&emoji, 18.))
            })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_emoji_picker(EmojiTarget::ChannelIcon, cx)));
        ui::field(t("channelForm.emoji"), div().flex().gap(px(6.)).items_center()
            .child(Popover::new("channel-emoji-popover", trigger)
                .side(Side::BelowStart)
                .width(px(super::chat::emoji_picker::WIDTH))
                .content((picking && !disabled).then(|| self.emoji_picker_panel(cx)))
                .on_close(move |_, cx| { let _ = app.update(cx, |app, cx| app.close_emoji_picker(cx)); }))
            .when(!emoji.is_empty(), |row| row.child(IconButton::new("clear-channel-emoji", "x").tooltip(t("native.channelSettings.removeEmoji")).disabled(disabled)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.form.remove(&ChannelField::Emoji.into());
                    cx.notify();
                })))))
    }

    /// Picked from the emoji picker opened for [`EmojiTarget::ChannelIcon`].
    pub(super) fn set_channel_icon(&mut self, emoji: &str, cx: &mut Context<Self>) {
        if self.channel_editor.is_some() {
            self.set_field(ChannelField::Emoji.into(), emoji);
            cx.notify();
        }
    }

    fn channel_permissions(&self, editor: &ChannelEditor, disabled: bool, cx: &mut Context<Self>) -> Div {
        let form = div().flex().flex_col().gap(px(8.)).child(ui::hint_text(t("native.channelSettings.chooseWhatEachRoleCan")));
        let Some(permissions) = &editor.permissions else {
            return form.child(Button::new("load-channel-roles").label(if editor.action.busy() { t("channelPermissions.loading") } else { t("native.channelSettings.loadRolePermissions") })
                .disabled(disabled).on_click(cx.listener(|this, _, _, cx| this.load_channel_permissions(cx))));
        };
        let Some(role) = permissions.table.roles.iter().find(|role| Some(&role.id) == permissions.selected.as_ref()) else {
            return form.child(ui::hint_text(t("channelPermissions.noRoles")));
        };
        let role_picker = div().flex().flex_wrap().gap(px(6.)).children(permissions.table.roles.iter().map(|entry| {
            let id = entry.id.clone();
            let unsaved = permissions.drafts.keys().any(|(role, _)| role == &id);
            Button::new(format!("channel-role-{id}")).label(entry.name.clone()).small().selected(id == role.id)
                .when(unsaved, |button| button.icon("pencil"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(permissions) = this.channel_editor.as_mut().and_then(|editor| editor.permissions.as_mut()) {
                        permissions.selected = Some(id.clone());
                        cx.notify();
                    }
                }))
        }));
        let role_id = role.id.clone();
        let resettable = role.permissions.iter().any(|(permission, grant)| {
            permissions.table.editable.contains(permission) && permissions.value(&role.id, permission, grant.allow).is_some()
        });
        let reset = Button::new("channel-role-reset").label(t("channelPermissions.reset")).small().disabled(disabled || !resettable).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(permissions) = this.channel_editor.as_mut().and_then(|editor| editor.permissions.as_mut()) {
                for permission in permissions.table.editable.clone() {
                    permissions.choose(&role_id, &permission, None);
                }
                cx.notify();
            }
        }));
        let sections = PERMISSIONS.iter().filter_map(|(heading, group)| {
            let rows: Vec<_> = group.iter().filter_map(|&permission| {
                let label = permission_label(permission);
                let grant = role.permissions.get(permission)?;
                let value = permissions.value(&role.id, permission, grant.allow);
                let editable = permissions.table.editable.iter().any(|item| item == permission);
                let inherited = grant.inherited;
                let row = div().flex().flex_wrap().gap(px(8.)).items_center().py(px(6.)).border_b_1().border_color(border())
                    .child(div().flex_1().text_size(text_small()).child(label)
                        .child(ui::hint_text(if !editable { t("channelPermissions.needPermission") } else if value.is_none() { t("native.channelSettings.inherited") } else { t("native.channelSettings.override") })))
                    .child(actions().children([(true, t("common.enabled")), (false, t("common.disabled"))].map(|(enabled, label)| {
                        let role_id = role.id.clone();
                        Button::new(format!("channel-grant-{permission}-{label}")).small().label(label).selected(value.unwrap_or(inherited) == enabled)
                            .disabled(disabled || !editable).on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(permissions) = this.channel_editor.as_mut().and_then(|editor| editor.permissions.as_mut()) {
                                    permissions.choose(&role_id, permission, (enabled != inherited).then_some(enabled));
                                    cx.notify();
                                }
                            }))
                    })));
                Some(row)
            }).collect();
            (!rows.is_empty()).then(|| div().flex().flex_col()
                .child(div().text_size(text_small()).text_color(muted_foreground()).child(t(heading))).children(rows))
        });
        form.child(role_picker).child(panel(&role.name, "").child(actions().child(reset)).children(sections))
    }
}
