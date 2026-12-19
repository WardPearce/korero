//! Live server administration (`ServerAdministration.svelte`).

mod accounts;
mod emojis;
mod invitations;
mod monitoring;
mod overview;

use crate::i18n::t;
use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, Context, IntoElement, Task};

use crate::app::{AdminTab, KoreroApp, RoomView, Route, TextField};
use crate::components::{Button, IconButton};
use crate::state::LiveServer;
use crate::ui;

use super::admin::{scroll_workspace, ADMIN_TABS};
use super::settings_support::SettingsAction;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ServerField {
    Motd,
    Banner,
    Attachment,
    AfkTimeout,
    UserSearch,
    Badge,
    RoleSearch,
    RoleName,
    RoleTalkPower,
    AuditActor,
    InvitationUses,
    EmojiName,
    EmojiRename,
}

impl ServerField {
    pub fn max_len(self) -> usize {
        match self {
            Self::Motd => 1_000,
            Self::Banner => 512,
            Self::UserSearch | Self::RoleSearch => 100,
            Self::RoleName => 80,
            Self::AuditActor => 36,
            Self::Badge | Self::EmojiName | Self::EmojiRename => 32,
            Self::Attachment => 16,
            Self::AfkTimeout | Self::RoleTalkPower => 4,
            Self::InvitationUses => 5,
        }
    }
}

impl From<ServerField> for TextField {
    fn from(field: ServerField) -> Self {
        Self::Server(field)
    }
}

#[derive(Default)]
pub(crate) struct ServerEditor {
    overview: overview::Overview,
    accounts: accounts::Accounts,
    monitoring: monitoring::Monitoring,
    invitations: invitations::InvitationEditor,
    emojis: emojis::EmojiEditor,
    metrics_refresh: Option<Task<()>>,
    pub(super) metrics_action: SettingsAction,
    pub(super) action: SettingsAction,
}

fn available_tabs(server: &LiveServer) -> impl Iterator<Item = (AdminTab, &'static str)> + '_ {
    ADMIN_TABS.iter().copied().filter(|(tab, _)| {
        let Some(info) = server.info.as_ref().filter(|info| info.server_administration) else { return false };
        let permission = match tab {
            AdminTab::Overview if info.extended_server_administration || info.banner_image_url.is_some() => "manageSettings",
            AdminTab::Users | AdminTab::Roles => "manageRoles",
            AdminTab::Metrics | AdminTab::Audit if info.extended_server_administration => "viewAdmin",
            AdminTab::Invitations => "manageInvitations",
            AdminTab::Emojis => "manageEmojis",
            _ => return false,
        };
        server.snapshot().is_some_and(|snapshot| snapshot.has_permission(permission))
    })
}

impl KoreroApp {
    fn server_tabs(&self) -> impl Iterator<Item = (AdminTab, &'static str)> + '_ {
        self.focused_live().into_iter().flat_map(available_tabs)
    }

    pub(crate) fn can_administer_server(&self, index: usize) -> bool {
        self.live.as_ref().is_none_or(|live| live.servers.get(index).is_some_and(|server| available_tabs(server).next().is_some()))
    }

    pub(crate) fn clear_server_editor(&mut self) {
        self.server_editor = None;
        self.form.retain(|field, _| !matches!(field, TextField::Server(_)));
        if matches!(self.active_field, Some(TextField::Server(_))) {
            self.active_field = None;
            self.selected_all = None;
        }
    }

    pub(crate) fn open_server_settings(&mut self, cx: &mut Context<Self>) {
        if self.live.is_none() {
            self.show_room(RoomView::ServerSettings, cx);
            return;
        }
        if self.room_view == RoomView::ServerSettings {
            if self.route != Route::Workspace {
                self.go(Route::Workspace, cx);
            }
            return;
        }
        let first = self.server_tabs().next();
        let Some((first, _)) = first else { return };
        self.show_room(RoomView::ServerSettings, cx);
        self.server_editor = Some(ServerEditor::default());
        self.set_field(ServerField::InvitationUses.into(), "1");
        self.select_server_tab(first, cx);
    }

    fn select_server_tab(&mut self, tab: AdminTab, cx: &mut Context<Self>) {
        let available = self.server_tabs().any(|(available, _)| available == tab);
        let Some(editor) = &mut self.server_editor else { return };
        if !available || editor.action.busy() {
            return;
        }
        editor.action = SettingsAction::default();
        editor.metrics_refresh = None;
        editor.metrics_action = SettingsAction::default();
        self.admin_tab = tab;
        match tab {
            AdminTab::Overview => self.load_server_overview(cx),
            AdminTab::Users | AdminTab::Roles => self.refresh_accounts(cx),
            AdminTab::Metrics => {
                self.refresh_metrics(cx);
                let timer = cx.background_executor().clone();
                let task = cx.spawn(async move |this, cx| loop {
                    timer.timer(Duration::from_secs(5)).await;
                    if this.update(cx, |app, cx| {
                        if app.route == Route::Workspace && app.modal.is_none() && app.focused_snapshot().is_some() {
                            app.refresh_metrics(cx);
                        }
                    }).is_err() {
                        break;
                    }
                });
                if let Some(editor) = &mut self.server_editor {
                    editor.metrics_refresh = Some(task);
                }
            }
            AdminTab::Audit => self.refresh_audit(cx),
            AdminTab::Invitations => self.load_invitations(cx),
            AdminTab::Emojis => self.load_emoji_catalog(cx),
        }
        cx.notify();
    }

    pub(crate) fn sync_server_editor(&mut self, cx: &mut Context<Self>) {
        let Some(state) = &self.server_editor else { return };
        let Some(snapshot) = self.focused_snapshot() else { return };
        let available: Vec<_> = self.server_tabs().map(|(tab, _)| tab).collect();
        if available.is_empty() {
            self.show_room(RoomView::Chat, cx);
        } else if !available.contains(&self.admin_tab) {
            self.server_editor.as_mut().unwrap().action = SettingsAction::default();
            self.select_server_tab(available[0], cx);
        } else if matches!(self.admin_tab, AdminTab::Roles | AdminTab::Users)
            && state.accounts.page.is_some()
            && state.accounts.revision != snapshot.accounts_revision
            && !state.action.busy()
            && self.modal.is_none()
            && self.route == Route::Workspace
        {
            self.refresh_accounts(cx);
        }
    }

    pub(crate) fn submit_server_field(&mut self, field: ServerField, cx: &mut Context<Self>) {
        if self.room_view != RoomView::ServerSettings || self.route != Route::Workspace {
            return;
        }
        match (self.admin_tab, field) {
            (AdminTab::Overview, ServerField::Banner | ServerField::Attachment | ServerField::AfkTimeout) => self.save_server_overview(cx),
            (AdminTab::Users, ServerField::UserSearch) => self.apply_user_filters(cx),
            (AdminTab::Users, ServerField::Badge) => self.save_server_badge(cx),
            (AdminTab::Roles, ServerField::RoleName | ServerField::RoleTalkPower) => self.save_server_role(cx),
            (AdminTab::Audit, ServerField::AuditActor) => self.apply_audit_filters(cx),
            (AdminTab::Invitations, ServerField::InvitationUses) => self.save_invitation(cx),
            (AdminTab::Emojis, ServerField::EmojiName) => self.upload_emoji(cx),
            (AdminTab::Emojis, ServerField::EmojiRename) => self.save_emoji_name(cx),
            _ => {}
        }
    }

    pub(crate) fn live_server_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = self.server_editor.as_ref();
        let busy = editor.is_some_and(|editor| editor.action.busy());
        let available: Vec<_> = self.server_tabs().collect();
        let content: AnyElement = match editor {
            Some(editor) if available.iter().any(|(tab, _)| *tab == self.admin_tab) => match self.admin_tab {
                AdminTab::Overview => self.server_overview(editor, cx).into_any_element(),
                AdminTab::Users => self.server_users(editor, cx).into_any_element(),
                AdminTab::Roles => self.server_roles(editor, cx).into_any_element(),
                AdminTab::Metrics => self.server_metrics(editor, cx).into_any_element(),
                AdminTab::Audit => self.server_audit(editor, cx).into_any_element(),
                AdminTab::Invitations => self.server_invitations(editor, cx).into_any_element(),
                AdminTab::Emojis => self.server_emojis(editor, cx).into_any_element(),
            },
            _ => ui::hint_text(if self.focused_snapshot().is_none() { t("native.serverSettings.reconnectToThisServerTo") } else { t("native.serverSettings.serverSettingsAreUnavailable") }).into_any_element(),
        };
        let tabs = div().flex().flex_wrap().gap(px(8.)).children(available.into_iter().map(|(tab, key)| {
            Button::new(format!("server-tab-{key}")).label(t(key)).selected(self.admin_tab == tab).disabled(busy)
                .on_click(cx.listener(move |this, _, _, cx| this.select_server_tab(tab, cx)))
        }));
        let header = ui::workspace_header()
            .child(ui::heading_icon("settings-2"))
            .child(ui::header_title(Some(&self.server_name()), t("audit.categories.server")))
            .child(IconButton::new("admin-close", "x").tooltip(t("admin.backToChat")).disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.show_room(RoomView::Chat, cx))));
        div().flex().flex_col().size_full()
            .child(header)
            .child(scroll_workspace("admin-scroll")
                .child(tabs)
                .children(editor.and_then(|editor| editor.action.feedback()))
                .when(busy, |page| page.child(ui::hint_text(t("admin.working"))))
                .child(content))
    }
}
