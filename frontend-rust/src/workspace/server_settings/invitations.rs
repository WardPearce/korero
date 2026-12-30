use crate::i18n::{t, t_with};
use chrono::{Months, Utc};
use gpui::{div, prelude::*, px, Context, Div, FontWeight};
use korero_client::administration::{invitation_path, CreatedInvitation, Invitation, InvitationAnalytics, Invitations};
use korero_client::session::now_ms;
use serde_json::{json, Map, Value};

use crate::app::KoreroApp;
use crate::components::{Button, Select};
use crate::theme::{border, ui_gap};
use crate::ui;

use super::super::admin::panel;
use super::super::settings_support::{actions, changed, number, SettingsScope};
use super::monitoring::local_date;
use super::{ServerEditor, ServerField};

const INVITATIONS: &str = "/api/v1/admin/invitations";
const ANALYTICS: &str = "/api/v1/admin/invitations/analytics";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Expiry {
    Keep,
    Hours(u64),
    Months(u32),
    Never,
}

/// Each expiry choice and its label's translation key.
const EXPIRIES: &[(Expiry, &str)] = &[
    (Expiry::Hours(1), "ban.duration.hour1"), (Expiry::Hours(2), "admin.expiry.hours2"), (Expiry::Hours(3), "admin.expiry.hours3"),
    (Expiry::Hours(6), "admin.expiry.hours6"), (Expiry::Hours(12), "admin.expiry.hours12"), (Expiry::Hours(24), "ban.duration.hours24"),
    (Expiry::Hours(168), "admin.expiry.week1"), (Expiry::Months(3), "admin.expiry.months3"), (Expiry::Never, "ban.duration.never"),
];

impl Expiry {
    fn timestamp(self, current: Option<i64>) -> Option<i64> {
        match self {
            Self::Keep => current,
            Self::Hours(hours) => Some(now_ms() + hours as i64 * 3_600_000),
            Self::Months(months) => Utc::now().checked_add_months(Months::new(months)).map(|date| date.timestamp_millis()),
            Self::Never => None,
        }
    }
}

pub(super) struct InvitationEditor {
    list: Option<Vec<Invitation>>,
    analytics: Option<InvitationAnalytics>,
    created: Option<(String, String)>,
    editing: Option<Invitation>,
    deleting: Option<String>,
    expiry: Expiry,
}

impl Default for InvitationEditor {
    fn default() -> Self {
        Self { list: None, analytics: None, created: None, editing: None, deleting: None, expiry: Expiry::Hours(24) }
    }
}

impl KoreroApp {
    pub(super) fn load_invitations(&mut self, cx: &mut Context<Self>) {
        self.run_settings(SettingsScope::Server, |session, _| async move {
            let (list, analytics) = futures::join!(session.get_json::<Invitations>(INVITATIONS), session.get_json::<InvitationAnalytics>(ANALYTICS));
            Ok((list?, analytics))
        }, |app, (list, analytics), cx| {
            let editor = app.server_editor.as_mut().unwrap();
            editor.invitations.list = Some(list.invitations);
            match analytics {
                Ok(analytics) => editor.invitations.analytics = Some(analytics),
                Err(error) => app.settings_error(SettingsScope::Server, error, cx),
            }
        }, cx);
    }

    fn edit_invitation(&mut self, invitation: Option<Invitation>, cx: &mut Context<Self>) {
        let uses = invitation.as_ref().map_or(Some(1), |invitation| invitation.uses_left);
        self.set_field(ServerField::InvitationUses.into(), uses.map(|value| value.to_string()).unwrap_or_default());
        if let Some(editor) = &mut self.server_editor {
            editor.invitations.expiry = if invitation.is_some() { Expiry::Keep } else { Expiry::Hours(24) };
            editor.invitations.editing = invitation;
            editor.invitations.deleting = None;
            cx.notify();
        }
    }

    pub(super) fn save_invitation(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.server_editor else { return };
        let state = &editor.invitations;
        let updating = state.editing.is_some();
        let uses = match number(&self.field_text(ServerField::InvitationUses.into()), t("native.serverSettings.invitations.uses"), (if updating { 0 } else { 1 })..=10_000) {
            Ok(value) => value,
            Err(error) => return self.settings_error(SettingsScope::Server, error, cx),
        };
        let mut body = Map::new();
        let expires_at = state.expiry.timestamp(state.editing.as_ref().and_then(|invitation| invitation.expires_at));

        if let Some(editing) = &state.editing {
            changed(&mut body, "usesLeft", editing.uses_left.map(u64::from), uses);
            changed(&mut body, "expiresAt", editing.expires_at, expires_at);
            if body.is_empty() {
                self.edit_invitation(None, cx);
                return;
            }
            let path = invitation_path(&editing.id);
            self.run_settings(SettingsScope::Server, move |session, _| async move { session.patch_json::<Invitation>(&path, &Value::Object(body)).await },
                |app, updated, cx| {
                    let editor = app.server_editor.as_mut().unwrap();
                    if let Some(row) = editor.invitations.list.iter_mut().flatten().find(|row| row.id == updated.id) {
                        *row = updated;
                    }
                    editor.action.notice = Some(t("native.serverSettings.invitations.invitationUpdated").into());
                    app.edit_invitation(None, cx);
                }, cx);
            return;
        }

        if let Some(uses) = uses { body.insert("uses".into(), json!(uses)); }
        if let Some(expires_at) = expires_at { body.insert("expiresAt".into(), json!(expires_at)); }
        self.run_settings(SettingsScope::Server, move |session, _| async move {
            let response: CreatedInvitation = session.post_json(INVITATIONS, &Value::Object(body)).await?;
            Ok((response.id, format!("{}#{}", session.http().origin(), response.token)))
        }, |app, link, cx| {
            app.server_editor.as_mut().unwrap().invitations.created = Some(link);
            app.load_invitations(cx);
        }, cx);
    }

    fn revoke_invitation(&mut self, id: String, cx: &mut Context<Self>) {
        let path = invitation_path(&id);
        self.run_settings(SettingsScope::Server, move |session, _| async move { session.delete_json::<Value>(&path, None).await },
            move |app, _, cx| {
                let editor = app.server_editor.as_mut().unwrap();
                let state = &mut editor.invitations;
                if let Some(list) = &mut state.list { list.retain(|invitation| invitation.id != id); }
                if state.created.as_ref().is_some_and(|(created, _)| created == &id) { state.created = None; }
                state.deleting = None;
                editor.action.notice = Some(t("native.serverSettings.invitations.invitationRevoked").into());
                if state.editing.as_ref().is_some_and(|invitation| invitation.id == id) {
                    app.edit_invitation(None, cx);
                }
            }, cx);
    }

    pub(super) fn server_invitations(&self, editor: &ServerEditor, cx: &mut Context<Self>) -> Div {
        let state = &editor.invitations;
        let busy = editor.action.busy();
        let editing = state.editing.is_some();
        let mut options = Vec::new();
        if let Some(invitation) = &state.editing {
            let label = invitation.expires_at.map_or_else(|| t("native.serverSettings.invitations.keepNoExpiration").into(), |date| t_with("native.serverSettings.invitations.keep", &[("localDate", &local_date(date))]));
            options.push((Expiry::Keep, label));
        }
        options.extend(EXPIRIES.iter().map(|(value, label)| (*value, t(label).to_owned())));
        let expiry = Select::new("invitation-expiry", options.iter().map(|(_, label)| label.clone()))
            .selected(options.iter().position(|(expiry, _)| *expiry == state.expiry)).disabled(busy)
            .on_select(cx.listener(move |this, &index: &usize, _, cx| {
                this.server_editor.as_mut().unwrap().invitations.expiry = options[index].0;
                cx.notify();
            }));
        let form = panel(if editing { t("native.serverSettings.invitations.editInvitation") } else { t("admin.createInvitationTitle") }, t("native.serverSettings.invitations.leaveUsesBlankForUnlimited"))
            .child(div().flex().flex_wrap().gap(px(8.))
                .child(ui::field(t("native.serverSettings.invitations.uses"), self.settings_input(ServerField::InvitationUses.into(), t("admin.unlimited"), busy, cx)).flex_1().min_w(px(125.)))
                .child(ui::field(t("native.serverSettings.invitations.expiration"), expiry).flex_1().min_w(px(165.))))
            .child(actions()
                .when(editing, |row| row.child(Button::new("cancel-invitation-edit").label(t("common.cancel")).disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.edit_invitation(None, cx)))))
                .child(Button::new("save-invitation").primary().label(if editing { t("native.serverSettings.invitations.saveInvitation") } else { t("admin.createInvitation") })
                    .disabled(busy).on_click(cx.listener(|this, _, _, cx| this.save_invitation(cx)))));
        let list = panel(t("audit.categories.invitation"), t("native.serverSettings.invitations.manageLinksThatCanBe"))
            .child(actions().child(Button::new("refresh-invitations").small().label(t("common.refresh")).disabled(busy)
                .on_click(cx.listener(|this, _, _, cx| this.load_invitations(cx)))))
            .when(state.list.as_ref().is_some_and(Vec::is_empty), |body| body.child(ui::hint_text(t("native.serverSettings.invitations.thereAreNoInvitationsYet"))))
            .children(state.list.iter().flatten().map(|invitation| self.invitation_row(editor, invitation, cx)));
        div().flex().flex_col().gap(ui_gap())
            .child(form)
            .when_some(state.created.as_ref(), |body, (_, url)| {
                let copy = url.clone();
                body.child(panel(t("admin.invitationLink"), t("native.serverSettings.invitations.copyThisLinkToShare"))
                    .child(div().min_w_0().truncate().child(url.clone()))
                    .child(actions().child(Button::new("copy-created-invitation").label(t("admin.copyLink")).icon("copy")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                            this.server_editor.as_mut().unwrap().action.notice = Some(t("native.serverSettings.invitations.invitationLinkCopied").into());
                            cx.notify();
                        })))))
            })
            .child(list)
            .children(state.analytics.as_ref().map(invitation_analytics))
    }

    fn invitation_row(&self, editor: &ServerEditor, invitation: &Invitation, cx: &mut Context<Self>) -> Div {
        let state = &editor.invitations;
        let busy = editor.action.busy();
        let id = &invitation.id;
        let status = if invitation.expires_at.is_some_and(|time| time <= now_ms()) { t("admin.status.expired") } else if invitation.uses_left == Some(0) { t("native.serverSettings.invitations.exhausted") } else { t("admin.status.active") };
        let expiry = invitation.expires_at.map_or_else(|| t("admin.noExpiration").into(), local_date);
        let uses = match invitation.uses_left {
            None => t("admin.unlimitedUses").into(),
            Some(1) => t("native.serverSettings.invitations.n1UseLeft").into(),
            Some(left) => t_with("native.serverSettings.invitations.usesLeft", &[("left", &left)]),
        };
        let author = state.analytics.as_ref().and_then(|analytics| analytics.inviters.iter().find(|row| Some(&row.account_id) == invitation.created_by.as_ref()));
        let row = div().flex().flex_wrap().gap(px(8.)).justify_between().items_center().pb(px(8.)).border_b_1().border_color(border())
            .child(div().flex_1().min_w_0()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(t_with("admin.invitation", &[("id", &id.chars().take(8).collect::<String>())])))
                .child(ui::hint_text(t_with("native.serverSettings.invitations.joined", &[("status", &status), ("uses", &invitation.uses), ("uses2", &uses), ("expiry", &expiry)])))
                .children(author.map(|author| ui::hint_text(t_with("admin.createdBy", &[("name", &author.display_name)])))));
        let target = id.clone();
        if state.deleting.as_ref() == Some(id) {
            return row.child(actions()
                .child(Button::new(format!("cancel-revoke-invitation-{id}")).small().label(t("common.cancel")).disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.server_editor.as_mut().unwrap().invitations.deleting = None;
                        cx.notify();
                    })))
                .child(Button::new(format!("confirm-revoke-invitation-{id}")).small().destructive().label(t("native.serverSettings.invitations.revokeInvitation")).disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| this.revoke_invitation(target.clone(), cx)))));
        }
        let invitation = invitation.clone();
        row.child(actions()
            .child(Button::new(format!("edit-invitation-{id}")).small().label(t("common.edit")).disabled(busy)
                .on_click(cx.listener(move |this, _, _, cx| this.edit_invitation(Some(invitation.clone()), cx))))
            .child(Button::new(format!("revoke-invitation-{id}")).small().label(t("settings.account.sessions.revoke")).disabled(busy)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.server_editor.as_mut().unwrap().invitations.deleting = Some(target.clone());
                    cx.notify();
                }))))
    }
}

fn invitation_analytics(analytics: &InvitationAnalytics) -> Div {
    let created: u64 = analytics.inviters.iter().map(|row| row.invitations).sum();
    let used: u64 = analytics.inviters.iter().map(|row| row.uses).sum();
    let people = analytics.inviters.len();
    let inviters = div().flex().flex_col().flex_1().min_w(px(170.)).gap(px(6.))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(t("admin.topInviters")))
        .when(analytics.inviters.is_empty(), |list| list.child(ui::hint_text(t("native.serverSettings.invitations.noInvitationsHaveBeenCreated"))))
        .children(analytics.inviters.iter().map(|inviter| {
            let invitations = invitation_count(inviter.invitations);
            div().child(inviter.display_name.clone()).child(ui::hint_text(t_with("native.serverSettings.invitations.joined2", &[("invitations", &invitations), ("uses", &inviter.uses)])))
        }));
    let redemptions = div().flex().flex_col().flex_1().min_w(px(170.)).gap(px(6.))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(t("admin.recentJoins")))
        .when(analytics.redemptions.is_empty(), |list| list.child(ui::hint_text(t("native.serverSettings.invitations.noOneHasJoinedUsing"))))
        .children(analytics.redemptions.iter().map(|joined| {
            div().child(joined.display_name.clone()).child(ui::hint_text(t_with("native.serverSettings.invitations.via", &[("invitedByName", &joined.invited_by_name), ("localDate", &local_date(joined.redeemed_at))])))
        }));
    let inviters_label = if people == 1 { t("native.serverSettings.invitations.n1Inviter").into() } else { t_with("native.serverSettings.invitations.inviters", &[("people", &people)]) };
    panel(t("admin.analytics"), &t_with("native.serverSettings.invitations.joined3", &[("invitationCount", &invitation_count(created)), ("used", &used), ("invitersLabel", &inviters_label)]))
        .child(div().flex().flex_wrap().gap(ui_gap()).child(inviters).child(redemptions))
}

fn invitation_count(count: u64) -> String {
    if count == 1 { t("native.serverSettings.invitations.n1Invitation").into() } else { t_with("admin.invitationCount_other", &[("count", &count)]) }
}
