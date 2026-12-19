use crate::i18n::{t, t_with};
use gpui::{div, prelude::*, px, Context, Div, FontWeight};
use korero_client::administration::{query_path, AccountBadge, AccountPage, AccountRoles, AdminAccount, RoleDefinition};
use korero_client::session::now_ms;
use korero_client::{Error, Result};
use serde_json::{json, Map, Value};

use crate::app::KoreroApp;
use crate::components::{Button, Checkbox, IconButton, Select};
use crate::theme::{border, text_caption, ui_gap};
use crate::ui;

use super::super::admin::panel;
use super::super::settings_support::{actions, changed, number, SettingsScope, BAN_LENGTHS, PERMISSIONS, permission_label};
use super::monitoring::local_date;
use super::{ServerEditor, ServerField};

const ACCOUNTS: &str = "/api/v1/admin/accounts";
const ACCOUNT_ROLES: &str = "/api/v1/admin/accounts/roles";
const ROLE_DEFINITION: &str = "/api/v1/admin/roles/definition";

/// Translation keys for the status filter, with the value sent for each.
const USER_STATUS: &[(&str, Option<&str>)] = &[("admin.anyStatus", None), ("admin.status.active", Some("active")), ("admin.banned", Some("banned"))];
/// Translation keys for each role template's name, with its permissions.
const ROLE_TEMPLATES: &[(&str, &[&str])] = &[
    ("admin.templates.listener", &["join"]),
    ("admin.templates.textOnly", &["join", "text"]),
    ("admin.templates.presenter", &["join", "speak", "shareScreen", "useCamera"]),
    ("admin.templates.channelManager", &["join", "speak", "text", "createChannels", "editChannels", "removeChannels", "move"]),
    ("admin.templates.invitationManager", &["join", "manageInvitations"]),
];

#[derive(Clone, Default)]
struct UserFilters {
    search: String,
    role: Option<String>,
    status: usize,
}

enum UserEdit {
    Badge(String),
    Ban(String, usize),
}

struct RoleDraft {
    original: Option<RoleDefinition>,
    permissions: Vec<String>,
    mentionable: bool,
    badge_hidden: bool,
    template: Option<&'static str>,
}

#[derive(Default)]
pub(super) struct Accounts {
    pub(super) page: Option<AccountPage>,
    pub(super) revision: Option<u64>,
    cursors: Vec<String>,
    filters: UserFilters,
    user_edit: Option<UserEdit>,
    role_draft: Option<RoleDraft>,
    role_filter: Option<String>,
    deleting_role: Option<String>,
}

impl KoreroApp {
    pub(super) fn refresh_accounts(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &self.server_editor {
            self.load_accounts(editor.accounts.cursors.clone(), editor.accounts.filters.clone(), cx);
        }
    }

    fn load_accounts(&mut self, cursors: Vec<String>, filters: UserFilters, cx: &mut Context<Self>) {
        let revision = self.focused_snapshot().and_then(|snapshot| snapshot.accounts_revision);
        let path = query_path(ACCOUNTS, &[
            ("after", cursors.last().map(String::as_str)),
            ("search", (!filters.search.is_empty()).then_some(filters.search.as_str())),
            ("role", filters.role.as_deref()),
            ("status", USER_STATUS[filters.status].1),
        ]);
        self.run_settings(SettingsScope::Server, move |session, _| async move { session.get_json(&path).await },
            move |app, page, cx| {
                let accounts = &mut app.server_editor.as_mut().unwrap().accounts;
                accounts.page = Some(page);
                accounts.revision = revision;
                accounts.cursors = cursors;
                accounts.filters = filters;
                app.sync_server_editor(cx);
            }, cx);
    }

    pub(super) fn apply_user_filters(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.server_editor else { return };
        let mut filters = editor.accounts.filters.clone();
        filters.search = self.field_text(ServerField::UserSearch.into()).trim().to_owned();
        self.load_accounts(Vec::new(), filters, cx);
    }

    fn role_name(&self, page: &AccountPage, id: &str) -> String {
        page.built_in_roles.iter().chain(&page.custom_roles).find(|role| role.id == id).map(|role| role.name.clone())
            .or_else(|| self.focused_snapshot()?.role_name(id).map(str::to_owned)).unwrap_or_else(|| t("native.serverSettings.accounts.unknownRole").into())
    }

    fn change_account_role(&mut self, account_id: &str, role: &str, add: bool, cx: &mut Context<Self>) {
        let Some(page) = self.server_editor.as_ref().and_then(|editor| editor.accounts.page.as_ref()) else { return };
        if !page.roles.iter().any(|id| id == role) {
            return;
        }
        let Some(account) = page.accounts.iter().find(|account| account.id == account_id && account.editable) else { return };
        let role_name = self.role_name(page, role);
        let account = account.clone();
        let payload = json!({ "accountId": account_id, "role": role });
        self.run_settings(SettingsScope::Server, move |session, _| async move {
            if add { session.post_json::<AccountRoles>(ACCOUNT_ROLES, &payload).await } else {
                session.delete_json::<AccountRoles>(ACCOUNT_ROLES, Some(&payload)).await
            }
        }, move |app, result, _| {
            let editor = app.server_editor.as_mut().unwrap();
            if let Some(row) = editor.accounts.account_mut(&account.id) {
                row.roles = Some(result.roles);
            }
            editor.action.notice = Some(if add {
                t_with("native.serverSettings.accounts.addedTo", &[("roleName", &role_name), ("displayName", &account.display_name)])
            } else {
                t_with("native.serverSettings.accounts.removedFrom", &[("roleName", &role_name), ("displayName", &account.display_name)])
            });
        }, cx);
    }

    pub(super) fn save_server_badge(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.server_editor else { return };
        let Some(UserEdit::Badge(id)) = &editor.accounts.user_edit else { return };
        let Some(account) = editor.accounts.account(id).filter(|account| account.badge_editable.unwrap_or(account.editable)).cloned() else { return };
        let draft = self.field_text(ServerField::Badge.into());
        let badge = draft.trim();
        let payload = json!({ "accountId": account.id, "badge": (!badge.is_empty()).then_some(badge) });
        self.run_settings(SettingsScope::Server, move |session, _| async move { session.patch_json::<AccountBadge>("/api/v1/admin/badges", &payload).await },
            move |app, result, _| {
                let editor = app.server_editor.as_mut().unwrap();
                if let Some(row) = editor.accounts.account_mut(&account.id) {
                    row.badge = result.badge;
                }
                editor.accounts.user_edit = None;
                editor.action.notice = Some(t_with("native.serverSettings.accounts.savedBadgeFor", &[("displayName", &account.display_name)]));
            }, cx);
    }

    fn toggle_account_ban(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.server_editor else { return };
        let Some(UserEdit::Ban(id, length)) = &editor.accounts.user_edit else { return };
        let Some(account) = editor.accounts.account(id).filter(|account| account.bannable).cloned() else { return };
        let banned = !account.banned;
        let duration = BAN_LENGTHS[*length].1.filter(|_| banned);
        let kind = if banned { "moderation.ban" } else { "moderation.unban" };
        let mut payload = json!({ "accountId": account.id });
        if let Some(seconds) = duration {
            payload["expiresInSeconds"] = json!(seconds);
        }
        self.run_settings(SettingsScope::Server, move |session, generation| async move { session.request_on(generation, kind, payload).await },
            move |app, _, _| {
                let editor = app.server_editor.as_mut().unwrap();
                if let Some(row) = editor.accounts.account_mut(&account.id) {
                    row.banned = banned;
                    row.banned_until = duration.map(|seconds| now_ms() + seconds as i64 * 1_000);
                }
                editor.accounts.user_edit = None;
                editor.action.notice = Some(format!("{} {}.", if banned { t("admin.banned") } else { t("native.serverSettings.accounts.unbanned") }, account.display_name));
            }, cx);
    }

    pub(super) fn server_users(&self, editor: &ServerEditor, cx: &mut Context<Self>) -> Div {
        let state = &editor.accounts;
        let busy = editor.action.busy();
        let search = div().flex().flex_wrap().items_center().gap(px(8.))
            .child(div().flex_1().min_w(px(160.)).child(self.settings_input(ServerField::UserSearch.into(), t("native.serverSettings.accounts.searchByNameOrAccount"), busy, cx)))
            .child(Button::new("search-users").label(t("native.serverSettings.accounts.search")).disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.apply_user_filters(cx))));
        let root = panel(t("admin.tabs.users"), t("native.serverSettings.accounts.assignRolesEditBadgesAnd")).child(search);
        let Some(page) = &state.page else {
            return root.child(Button::new("load-users").label(t("admin.loadUsers")).disabled(busy).on_click(cx.listener(|this, _, _, cx| this.refresh_accounts(cx))));
        };
        let role_ids: Vec<_> = std::iter::once(None).chain(if page.all_roles.is_empty() { &page.roles } else { &page.all_roles }.iter().cloned().map(Some)).collect();
        let selected_role = role_ids.iter().position(|id| id == &state.filters.role);
        let role_select = Select::new("user-role-filter", role_ids.iter().map(|id| id.as_ref().map_or_else(|| t("admin.allRoles").into(), |id| self.role_name(page, id))))
            .selected(selected_role).disabled(busy).on_select(cx.listener(move |this, &index: &usize, _, cx| {
                if let Some(editor) = &this.server_editor {
                    let filters = UserFilters { role: role_ids[index].clone(), search: this.field_text(ServerField::UserSearch.into()).trim().to_owned(), ..editor.accounts.filters.clone() };
                    this.load_accounts(Vec::new(), filters, cx);
                }
            }));
        let status = Select::new("user-status-filter", USER_STATUS.iter().map(|(label, _)| t(label))).selected(Some(state.filters.status)).disabled(busy)
            .on_select(cx.listener(|this, &index, _, cx| {
                if let Some(editor) = &this.server_editor {
                    let filters = UserFilters { status: index, search: this.field_text(ServerField::UserSearch.into()).trim().to_owned(), ..editor.accounts.filters.clone() };
                    this.load_accounts(Vec::new(), filters, cx);
                }
            }));
        let previous = {
            let mut cursors = state.cursors.clone();
            cursors.pop();
            let filters = state.filters.clone();
            Button::new("users-previous").label(t("common.previous")).disabled(busy || state.cursors.is_empty())
                .on_click(cx.listener(move |this, _, _, cx| this.load_accounts(cursors.clone(), filters.clone(), cx)))
        };
        let next = {
            let mut cursors = state.cursors.clone();
            cursors.extend(page.next.clone());
            let filters = state.filters.clone();
            Button::new("users-next").label(t("common.next")).disabled(busy || page.next.is_none())
                .on_click(cx.listener(move |this, _, _, cx| this.load_accounts(cursors.clone(), filters.clone(), cx)))
        };
        root.child(div().flex().flex_wrap().gap(px(8.))
            .child(ui::field(t("native.serverSettings.accounts.role"), role_select).w(px(180.)))
            .child(ui::field(t("native.serverSettings.accounts.status"), status).w(px(160.)))
            .child(Button::new("clear-user-filters").label(t("admin.clearFilters")).ghost().disabled(busy).self_end().on_click(cx.listener(|this, _, _, cx| {
                this.form.remove(&ServerField::UserSearch.into());
                this.load_accounts(Vec::new(), UserFilters::default(), cx);
            }))))
            .when(page.accounts.is_empty(), |body| body.child(ui::hint_text(t("admin.noUsersMatch"))))
            .children(page.accounts.iter().map(|account| self.server_user_row(state, page, account, busy, cx)))
            .child(actions().child(previous).child(ui::hint_text(t_with("admin.page", &[("page", &(state.cursors.len() + 1))]))).child(next))
    }

    fn server_user_row(&self, state: &Accounts, page: &AccountPage, account: &AdminAccount, busy: bool, cx: &mut Context<Self>) -> Div {
        let id = &account.id;
        let avatar = self.account_avatar(&account.display_name, Some(id), 32., cx);
        let role_chips = account.held_roles().iter().map(|role| {
            let name = self.role_name(page, role);
            let removable = account.editable && page.roles.contains(role);
            let (account_id, role) = (id.clone(), role.clone());
            div().flex().items_center().gap(px(2.)).child(ui::badge(name.clone(), true))
                .when(removable, |chip| chip.child(IconButton::new(format!("remove-{account_id}-{role}"), "x").small().tooltip(t_with("admin.removeRole", &[("role", &name)]))
                    .disabled(busy).on_click(cx.listener(move |this, _, _, cx| this.change_account_role(&account_id, &role, false, cx)))))
        });
        let addable: Vec<_> = page.roles.iter().filter(|role| account.editable && !account.held_roles().contains(role)).cloned().collect();
        let add_role = (!addable.is_empty()).then(|| {
            let account_id = id.clone();
            Select::new(format!("add-role-{id}"), addable.iter().map(|role| self.role_name(page, role)))
                .value(t("admin.addRole")).disabled(busy).on_select(cx.listener(move |this, &index: &usize, _, cx| this.change_account_role(&account_id, addable[index].as_str(), true, cx)))
        });
        let badge_id = id.clone();
        let badge = account.badge.clone().unwrap_or_default();
        let ban_id = id.clone();
        let ban_label = if account.banned { t("admin.unban") } else { t("admin.ban") };
        let row = div().flex().flex_col().gap(px(8.)).pb(px(10.)).border_b_1().border_color(border())
            .child(div().flex().items_center().gap(px(8.))
                .child(avatar)
                .child(div().flex_1().min_w_0()
                    .child(div().flex().flex_wrap().items_center().gap(px(6.)).font_weight(FontWeight::SEMIBOLD).child(account.display_name.clone())
                        .children(account.badge.clone().map(|badge| ui::badge(badge, false)))
                        .when(account.banned, |line| line.child(ui::badge(account.banned_until.map_or_else(|| t("admin.banned").into(), |until| t_with("admin.bannedUntil", &[("date", &local_date(until))])), false))))
                    .child(ui::hint_text(id.clone()).text_size(text_caption()))))
            .child(div().flex().flex_wrap().items_center().gap(px(6.)).children(role_chips)
                .children(add_role.map(|select| div().w(px(130.)).child(select))))
            .child(actions()
                .when(account.badge_editable.unwrap_or(account.editable), |line| line.child(
                    Button::new(format!("edit-badge-{id}")).small().label(t("admin.editBadge")).disabled(busy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_field(ServerField::Badge.into(), badge.clone());
                            if let Some(editor) = &mut this.server_editor {
                                editor.accounts.user_edit = Some(UserEdit::Badge(badge_id.clone()));
                                cx.notify();
                            }
                        })),
                ))
                .when(account.bannable, |line| line.child(Button::new(format!("edit-ban-{id}")).small().label(ban_label).disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(editor) = &mut this.server_editor {
                            editor.accounts.user_edit = Some(UserEdit::Ban(ban_id.clone(), 0));
                            cx.notify();
                        }
                    })))));
        let cancel = || Button::new(format!("cancel-user-edit-{id}")).label(t("common.cancel")).disabled(busy)
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(editor) = &mut this.server_editor {
                    editor.accounts.user_edit = None;
                    cx.notify();
                }
            }));
        match &state.user_edit {
            Some(UserEdit::Badge(target)) if target == id => row.child(panel(t("native.serverSettings.accounts.badge"), t("native.serverSettings.accounts.clearFieldToRemoveBadge"))
                .child(self.settings_input(ServerField::Badge.into(), t("common.optional"), busy, cx))
                .child(actions().child(cancel()).child(Button::new("save-badge").primary().label(t("admin.saveBadge")).disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.save_server_badge(cx)))))),
            Some(UserEdit::Ban(target, length)) if target == id => row.child(panel(if account.banned { t("native.serverSettings.accounts.unbanThisUser") } else { t("native.serverSettings.accounts.banThisUser") }, "")
                .when(!account.banned, |form| form.child(ui::field(t("native.serverSettings.accounts.banDuration"), Select::new("ban-length", BAN_LENGTHS.iter().map(|(label, _)| t(label)))
                    .selected(Some(*length)).disabled(busy).on_select(cx.listener(|this, &index, _, cx| {
                        if let Some(UserEdit::Ban(_, length)) = this.server_editor.as_mut().and_then(|editor| editor.accounts.user_edit.as_mut()) {
                            *length = index;
                            cx.notify();
                        }
                    })))))
                .child(actions().child(cancel()).child(Button::new("confirm-ban").destructive().label(ban_label).disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_account_ban(cx)))))),
            _ => row,
        }
    }

    fn open_role_editor(&mut self, role: Option<RoleDefinition>, cx: &mut Context<Self>) {
        self.set_field(ServerField::RoleName.into(), role.as_ref().map(|role| role.name.clone()).unwrap_or_default());
        self.set_field(ServerField::RoleTalkPower.into(), role.as_ref().and_then(|role| role.talk_power).unwrap_or(0).to_string());
        if let Some(editor) = &mut self.server_editor {
            editor.accounts.deleting_role = None;
            editor.accounts.role_draft = Some(RoleDraft {
                permissions: role.as_ref().map(|role| role.permissions.clone()).unwrap_or_default(),
                mentionable: role.as_ref().is_some_and(|role| role.mentionable),
                badge_hidden: role.as_ref().is_some_and(|role| role.badge_hidden),
                original: role,
                template: None,
            });
            cx.notify();
        }
    }

    fn role_changes(&self, draft: &RoleDraft, talk_power: bool) -> Result<Map<String, Value>> {
        let original = draft.original.as_ref();
        let name = self.field_text(ServerField::RoleName.into());
        let name = name.trim();
        let mut body = Map::new();
        if original.is_none_or(|role| role.renamable) {
            if name.is_empty() {
                return Err(Error::Protocol(t("native.serverSettings.accounts.enterRoleName").into()));
            }
            changed(&mut body, "name", original.map_or("", |role| role.name.as_str()), name);
            changed(&mut body, "badgeHidden", original.is_some_and(|role| role.badge_hidden), draft.badge_hidden);
        }
        if original.is_none_or(|role| role.editable) {
            let same_permissions = original.is_some_and(|role| {
                role.permissions.len() == draft.permissions.len() && role.permissions.iter().all(|permission| draft.permissions.contains(permission))
            });
            if !same_permissions {
                body.insert("permissions".into(), json!(draft.permissions));
            }
            changed(&mut body, "mentionable", original.is_some_and(|role| role.mentionable), draft.mentionable);
        }
        if talk_power && original.is_none_or(|role| role.talk_power.is_some() && (role.editable || role.renamable)) {
            let power = number(&self.field_text(ServerField::RoleTalkPower.into()), t("admin.talkPower"), 0..=1_000)?
                .ok_or_else(|| Error::Protocol(t("native.serverSettings.accounts.enterTalkPowerValue").into()))?;
            changed(&mut body, "talkPower", original.and_then(|role| role.talk_power).map(u64::from).unwrap_or(0), power);
        }
        Ok(body)
    }

    pub(super) fn save_server_role(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.server_editor else { return };
        let Some(draft) = &editor.accounts.role_draft else { return };
        let Some(page) = editor.accounts.page.as_ref().filter(|page| page.can_define_roles) else { return };
        let mut body = match self.role_changes(draft, talk_power_supported(page)) {
            Ok(body) => body,
            Err(error) => return self.settings_error(SettingsScope::Server, error, cx),
        };
        if body.is_empty() {
            self.server_editor.as_mut().unwrap().accounts.role_draft = None;
            cx.notify();
            return;
        }
        let edit = draft.original.is_some();
        if let Some(role) = &draft.original {
            body.insert("id".into(), json!(role.id));
        }
        let body = Value::Object(body);
        self.run_settings(SettingsScope::Server, move |session, _| async move {
            if edit { session.patch_json::<RoleDefinition>(ROLE_DEFINITION, &body).await } else {
                session.post_json::<RoleDefinition>("/api/v1/admin/roles", &body).await
            }
        }, move |app, mut role, _| {
            let editor = app.server_editor.as_mut().unwrap();
            editor.accounts.role_draft = None;
            if let Some(page) = &mut editor.accounts.page {
                if edit {
                    if let Some(row) = page.built_in_roles.iter_mut().chain(&mut page.custom_roles).find(|row| row.id == role.id) {
                        role.editable = row.editable;
                        role.renamable = row.renamable;
                        role.default_permissions.clone_from(&row.default_permissions);
                        *row = role.clone();
                    }
                } else {
                    page.roles.push(role.id.clone());
                    if !page.all_roles.is_empty() {
                        page.all_roles.push(role.id.clone());
                    }
                    role.renamable = true;
                    page.custom_roles.push(role.clone());
                }
            }
            editor.action.notice = Some(format!("{} {}.", if edit { t("native.serverSettings.accounts.saved") } else { t("native.serverSettings.accounts.created") }, role.name));
        }, cx);
    }

    fn delete_server_role(&mut self, id: String, cx: &mut Context<Self>) {
        let body = json!({ "id": id });
        self.run_settings(SettingsScope::Server, move |session, _| async move { session.delete_json::<Value>(ROLE_DEFINITION, Some(&body)).await },
            move |app, _, _| {
                let editor = app.server_editor.as_mut().unwrap();
                editor.accounts.deleting_role = None;
                if let Some(page) = &mut editor.accounts.page {
                    page.roles.retain(|role| role != &id);
                    page.all_roles.retain(|role| role != &id);
                    page.custom_roles.retain(|role| role.id != id);
                    for account in &mut page.accounts {
                        let roles = account.held_roles().iter().filter(|role| **role != id).cloned().collect();
                        account.roles = Some(roles);
                    }
                }
                editor.action.notice = Some(t("native.serverSettings.accounts.roleDeleted").into());
            }, cx);
    }

    pub(super) fn server_roles(&self, editor: &ServerEditor, cx: &mut Context<Self>) -> Div {
        let busy = editor.action.busy();
        let Some(page) = &editor.accounts.page else {
            return panel(t("audit.categories.role"), "").child(Button::new("load-roles").label(t("admin.loadRoles")).disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.refresh_accounts(cx))));
        };
        if !page.can_define_roles {
            return panel(t("audit.categories.role"), t("native.serverSettings.accounts.assignExistingRolesFromUsers"));
        }
        if let Some(draft) = &editor.accounts.role_draft {
            return self.server_role_form(page, draft, busy, cx);
        }
        let term = self.field_text(ServerField::RoleSearch.into()).trim().to_lowercase();
        let roles = page.built_in_roles.iter().map(|role| (role, true)).chain(page.custom_roles.iter().map(|role| (role, false)));
        let options: Vec<_> = std::iter::once((None, t("admin.anyPermission"))).chain(PERMISSIONS.iter().flat_map(|(_, group)| group.iter())
            .filter(|permission| roles.clone().any(|(role, _)| role.permissions.iter().any(|held| held == *permission)))
            .map(|&permission| (Some(permission), permission_label(permission)))).collect();
        let selected = options.iter().position(|(id, _)| *id == editor.accounts.role_filter.as_deref());
        let filter = Select::new("role-permission-filter", options.iter().map(|(_, label)| *label)).selected(selected).disabled(busy)
            .on_select(cx.listener(move |this, &index: &usize, _, cx| {
                if let Some(editor) = &mut this.server_editor {
                    editor.accounts.role_filter = options[index].0.map(str::to_owned);
                    cx.notify();
                }
            }));
        let visible: Vec<_> = roles.filter(|(role, _)| role.name.to_lowercase().contains(&term) && editor.accounts.role_filter.as_ref()
            .is_none_or(|permission| role.permissions.contains(permission))).collect();
        panel(t("audit.categories.role"), t("native.serverSettings.accounts.configureServerWidePermissionsAnd"))
            .child(div().flex().flex_wrap().gap(px(8.))
                .child(div().flex_1().min_w(px(140.)).child(self.settings_input(ServerField::RoleSearch.into(), t("admin.searchRoles"), busy, cx)))
                .child(div().w(px(190.)).child(filter))
                .child(Button::new("create-server-role").label(t("admin.createRole")).icon("plus").disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.open_role_editor(None, cx)))))
            .when(visible.is_empty(), |body| body.child(ui::hint_text(t("native.serverSettings.accounts.noRolesMatchTheseFilters"))))
            .children(visible.into_iter().map(|(role, built_in)| self.server_role_row(editor, page, role, built_in, cx)))
    }

    fn server_role_row(&self, editor: &ServerEditor, page: &AccountPage, role: &RoleDefinition, built_in: bool, cx: &mut Context<Self>) -> Div {
        let busy = editor.action.busy();
        let id = role.id.clone();
        let deletable = !built_in && self.focused_live().and_then(|server| server.info.as_ref()).is_some_and(|info| info.extended_server_administration);
        let confirming = editor.accounts.deleting_role.as_ref() == Some(&id);
        let mut editable_role = role.clone();
        editable_role.editable |= !built_in;
        let count = role.permissions.len();
        let permissions = if count == 1 { t("native.serverSettings.accounts.n1Permission").into() } else { t_with("native.serverSettings.accounts.permissions", &[("count", &count)]) };
        div().flex().flex_wrap().items_center().gap(px(8.)).pb(px(10.)).border_b_1().border_color(border())
            .child(div().flex_1().min_w_0()
                .child(div().flex().flex_wrap().items_center().gap(px(6.)).font_weight(FontWeight::SEMIBOLD).child(role.name.clone())
                    .child(ui::badge(if built_in { t("admin.builtIn") } else { t("admin.custom") }, false))
                    .when(page.default_role.as_ref() == Some(&role.id), |row| row.child(ui::badge(t("admin.default"), true))))
                .child(ui::hint_text(permissions)))
            .child(if confirming {
                actions().child(Button::new(format!("cancel-role-delete-{id}")).small().label(t("common.cancel")).disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.server_editor.as_mut().unwrap().accounts.deleting_role = None;
                        cx.notify();
                    })))
                    .child(Button::new(format!("confirm-role-delete-{id}")).small().destructive().label(t("native.serverSettings.accounts.deleteRole")).disabled(busy)
                        .on_click(cx.listener(move |this, _, _, cx| this.delete_server_role(id.clone(), cx))))
            } else {
                actions().when(editable_role.editable || editable_role.renamable, |row| row.child(
                    Button::new(format!("edit-role-{id}")).small().label(if editable_role.editable { t("common.edit") } else { t("admin.rename") }).disabled(busy)
                        .on_click(cx.listener(move |this, _, _, cx| this.open_role_editor(Some(editable_role.clone()), cx))),
                )).when(deletable, |row| row.child(Button::new(format!("delete-role-{id}")).small().label(t("common.delete")).disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.server_editor.as_mut().unwrap().accounts.deleting_role = Some(id.clone());
                        cx.notify();
                    }))))
            })
    }

    fn server_role_form(&self, page: &AccountPage, draft: &RoleDraft, busy: bool, cx: &mut Context<Self>) -> Div {
        let role = draft.original.as_ref();
        let title = role.map_or_else(|| t("admin.createRole").into(), |role| t_with("admin.editRole", &[("name", &role.name)]));
        let renamable = role.is_none_or(|role| role.renamable);
        let editable = role.is_none_or(|role| role.editable);
        let default_role = role.is_some_and(|role| page.default_role.as_ref() == Some(&role.id));
        let groups = PERMISSIONS.iter().filter_map(|(heading, permissions)| {
            let fields: Vec<_> = permissions.iter().filter(|id| page.assignable_permissions.iter().any(|permission| permission == *id)).map(|&id| {
                Checkbox::new(format!("role-grant-{id}"), permission_label(id), draft.permissions.iter().any(|permission| permission == id))
                    .disabled(busy || (default_role && !page.registration_permissions.iter().any(|permission| permission == id)))
                    .on_toggle(cx.listener(move |this, &checked, _, cx| {
                        if let Some(draft) = this.server_editor.as_mut().and_then(|editor| editor.accounts.role_draft.as_mut()) {
                            if checked {
                                draft.permissions.push(id.into());
                            } else {
                                draft.permissions.retain(|permission| permission != id);
                            }
                            cx.notify();
                        }
                    }))
            }).collect();
            (!fields.is_empty()).then(|| panel(t(heading), "").children(fields))
        });
        let templates: Vec<_> = ROLE_TEMPLATES.iter().copied().filter(|(_, permissions)| {
            permissions.iter().all(|id| page.assignable_permissions.iter().any(|permission| permission == id))
        }).collect();
        panel(&title, "")
            .when(role.is_none() && !templates.is_empty(), |form| form.child(ui::field(t("admin.template"), Select::new("role-template", templates.iter().map(|(name, _)| t(name)))
                .value(draft.template.unwrap_or(t("native.serverSettings.accounts.chooseTemplate")))
                .disabled(busy).on_select(cx.listener(move |this, &index: &usize, _, cx| {
                    let (name, permissions) = templates[index];
                    let name = t(name);
                    this.set_field(ServerField::RoleName.into(), name);
                    if let Some(draft) = this.server_editor.as_mut().and_then(|editor| editor.accounts.role_draft.as_mut()) {
                        draft.template = Some(name);
                        draft.permissions = permissions.iter().map(|permission| (*permission).to_owned()).collect();
                        cx.notify();
                    }
                })))))
            .when(renamable, |form| form
                .child(ui::field(t("admin.roleName"), self.settings_input(ServerField::RoleName.into(), "", busy, cx)))
                .child(Checkbox::new("role-hide-badge", t("native.serverSettings.accounts.hideRoleBadge"), draft.badge_hidden).disabled(busy)
                    .on_toggle(cx.listener(|this, &checked, _, cx| {
                        if let Some(draft) = this.server_editor.as_mut().and_then(|editor| editor.accounts.role_draft.as_mut()) {
                            draft.badge_hidden = checked;
                            cx.notify();
                        }
                    }))))
            .when(talk_power_supported(page) && role.is_none_or(|role| role.talk_power.is_some()) && (editable || renamable), |form| form
                .child(ui::field(t("admin.talkPower"), self.settings_input(ServerField::RoleTalkPower.into(), "0", busy, cx)))
                .child(ui::hint_text(t("native.serverSettings.accounts.membersUseHighestTalkPower"))))
            .when(editable, |form| form
                .when(default_role, |form| form.child(ui::hint_text(t("native.serverSettings.accounts.defaultRoleIsLimitedTo"))))
                .child(Checkbox::new("role-mentionable", t("native.serverSettings.accounts.allowRoleMentions"), draft.mentionable).disabled(busy)
                    .on_toggle(cx.listener(|this, &checked, _, cx| {
                        if let Some(draft) = this.server_editor.as_mut().and_then(|editor| editor.accounts.role_draft.as_mut()) {
                            draft.mentionable = checked;
                            cx.notify();
                        }
                    })))
                .child(div().flex().flex_col().gap(ui_gap()).children(groups)))
            .child(actions()
                .when_some(role.filter(|_| editable).and_then(|role| role.default_permissions.clone()), |actions, defaults| {
                    actions.child(Button::new("restore-role-defaults").label(t("admin.restoreDefaults")).disabled(busy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(draft) = this.server_editor.as_mut().and_then(|editor| editor.accounts.role_draft.as_mut()) {
                                draft.permissions.clone_from(&defaults);
                                cx.notify();
                            }
                        })))
                })
                .child(Button::new("cancel-role-edit").label(t("common.cancel")).disabled(busy).on_click(cx.listener(|this, _, _, cx| {
                    this.server_editor.as_mut().unwrap().accounts.role_draft = None;
                    cx.notify();
                })))
                .child(Button::new("save-role").primary().label(if role.is_some() { t("admin.saveRole") } else { t("admin.createRole") }).disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.save_server_role(cx)))))
    }
}

impl Accounts {
    fn account(&self, id: &str) -> Option<&AdminAccount> {
        self.page.as_ref()?.accounts.iter().find(|account| account.id == id)
    }

    fn account_mut(&mut self, id: &str) -> Option<&mut AdminAccount> {
        self.page.as_mut()?.accounts.iter_mut().find(|account| account.id == id)
    }
}

fn talk_power_supported(page: &AccountPage) -> bool {
    page.built_in_roles.iter().chain(&page.custom_roles).any(|role| role.talk_power.is_some())
}
