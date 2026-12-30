use crate::i18n::{t, t_with};
use chrono::{DateTime, Local, Utc};
use gpui::{div, prelude::*, px, Context, Div, FontWeight};
use korero_client::administration::{query_path, AuditPage, ServerMetrics, StorageBudget};
use serde_json::Value;

use crate::app::KoreroApp;
use crate::components::{Button, Progress, Select};
use crate::theme::{border, text_heading, text_small, ui_gap};
use crate::ui;

use super::super::admin::panel;
use super::super::settings_support::{actions, SettingsScope};
use super::{ServerEditor, ServerField};

/// Translation keys for the category filter, with the prefix sent for each.
const AUDIT_CATEGORIES: &[(&str, Option<&str>)] = &[
    ("audit.categories.all", None), ("audit.categories.account", Some("account")), ("audit.categories.connection", Some("connection")),
    ("audit.categories.voice", Some("voice")), ("audit.categories.channel", Some("channel")), ("audit.categories.role", Some("role")),
    ("audit.categories.moderation", Some("moderation")), ("audit.categories.invitation", Some("invitation")), ("audit.categories.server", Some("server")),
    ("audit.categories.message", Some("message")),
];

#[derive(Clone, Default)]
struct AuditFilters {
    category: usize,
    actor: String,
}

#[derive(Default)]
pub(super) struct Monitoring {
    metrics: Option<ServerMetrics>,
    audit: Option<AuditPage>,
    cursors: Vec<u64>,
    filters: AuditFilters,
    draft_category: usize,
}

impl KoreroApp {
    pub(super) fn refresh_metrics(&mut self, cx: &mut Context<Self>) {
        self.run_settings(SettingsScope::Metrics, |session, _| async move { session.get_json("/api/v1/admin/metrics").await }, |app, metrics, _| {
            app.server_editor.as_mut().unwrap().monitoring.metrics = Some(metrics);
        }, cx);
    }

    pub(super) fn server_metrics(&self, editor: &ServerEditor, cx: &mut Context<Self>) -> Div {
        let action = &editor.metrics_action;
        let metrics = editor.monitoring.metrics.as_ref();
        let header = div().flex().flex_wrap().justify_between().items_center().gap(px(8.))
            .child(ui::hint_text(metrics.map_or_else(|| t("metrics.label").into(), |metrics| t_with("native.serverSettings.monitoring.updatedRefreshesEvery5Seconds", &[("localDate", &local_date(metrics.sampled_at))]))))
            .child(Button::new("refresh-metrics").small().label(if action.busy() { t("native.serverSettings.monitoring.refreshing") } else { t("common.refresh") })
                .disabled(action.busy()).on_click(cx.listener(|this, _, _, cx| this.refresh_metrics(cx))));
        let content = div().flex().flex_col().gap(ui_gap()).child(header).children(action.feedback());
        let Some(metrics) = metrics else { return content };
        let connections = &metrics.connections;
        let bandwidth = &metrics.bandwidth;
        let storage = &metrics.storage;
        content
            .child(panel(t("metrics.connectedUsers"), t("metrics.connectedUsersHint"))
                .child(stats([(t("metrics.usersOnline"), connections.users.to_string()), (t("audit.categories.connection"), connections.connections.to_string()), (t("settings.notifications.appSounds.voice"), connections.voice_channels.to_string())]))
                .child(meter(t("metrics.capacity"), connections.connections.to_string(), connections.max_users.to_string(), ratio(connections.connections as f64, connections.max_users as f64))))
            .child(panel(t("metrics.bandwidth"), t("metrics.bandwidthHint"))
                .child(stats([(t("metrics.inbound"), bitrate(bandwidth.inbound_bitrate)), (t("metrics.outbound"), bitrate(bandwidth.outbound_bitrate)), (t("metrics.transports"), bandwidth.transports.to_string())]))
                .child(meter(t("metrics.outboundCapacity"), bitrate(bandwidth.outbound_bitrate), bitrate(bandwidth.egress_limit), ratio(bandwidth.outbound_bitrate, bandwidth.egress_limit))))
            .child(panel(t("metrics.storage"), &t_with("native.serverSettings.monitoring.serverDatabase", &[("bytes", &bytes(storage.database.bytes))]))
                .child(storage_meter(t("audit.categories.message"), &storage.messages))
                .when(storage.attachments.enabled, |body| body.child(storage_meter(t("metrics.attachments"), &storage.attachments.budget)))
                .child(storage_meter(t("metrics.hostedAccounts"), &storage.hosted_accounts.budget))
                .child(ui::hint_text(t_with("native.serverSettings.monitoring.ofAccountsRegistration", &[("accounts", &storage.hosted_accounts.accounts), ("accountLimit", &storage.hosted_accounts.account_limit), ("registration", &storage.hosted_accounts.registration)])))
                .when_some(storage.custom_emojis.as_ref(), |body, custom| body
                    .child(storage_meter(t("metrics.customEmojis"), &custom.budget))
                    .child(ui::hint_text(t_with("admin.emojis.count", &[("used", &custom.count), ("limit", &custom.count_limit)])))))
    }

    pub(super) fn apply_audit_filters(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &self.server_editor {
            let filters = AuditFilters { category: editor.monitoring.draft_category, actor: self.field_text(ServerField::AuditActor.into()).trim().to_owned() };
            self.load_audit(Vec::new(), filters, cx);
        }
    }

    pub(super) fn refresh_audit(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &self.server_editor {
            self.load_audit(editor.monitoring.cursors.clone(), editor.monitoring.filters.clone(), cx);
        }
    }

    fn load_audit(&mut self, cursors: Vec<u64>, filters: AuditFilters, cx: &mut Context<Self>) {
        let before = cursors.last().map(u64::to_string);
        let path = query_path("/api/v1/admin/audit", &[
            ("before", before.as_deref()),
            ("actorId", (!filters.actor.is_empty()).then_some(filters.actor.as_str())),
            ("prefix", AUDIT_CATEGORIES[filters.category].1),
        ]);
        self.run_settings(SettingsScope::Server, move |session, _| async move { session.get_json(&path).await },
            move |app, audit, _| {
                let monitoring = &mut app.server_editor.as_mut().unwrap().monitoring;
                monitoring.audit = Some(audit);
                monitoring.cursors = cursors;
                monitoring.filters = filters;
            }, cx);
    }

    pub(super) fn server_audit(&self, editor: &ServerEditor, cx: &mut Context<Self>) -> Div {
        let busy = editor.action.busy();
        let state = &editor.monitoring;
        let form = div().flex().flex_wrap().gap(px(8.)).items_end()
            .child(ui::field(t("native.serverSettings.monitoring.category"), Select::new("audit-category", AUDIT_CATEGORIES.iter().map(|(label, _)| t(label)))
                .selected(Some(state.draft_category)).disabled(busy)
                .on_select(cx.listener(|this, &index, _, cx| {
                    this.server_editor.as_mut().unwrap().monitoring.draft_category = index;
                    cx.notify();
                }))).w(px(155.)))
            .child(ui::field(t("audit.actorId"), self.settings_input(ServerField::AuditActor.into(), t("common.optional"), busy, cx)).flex_1().min_w(px(160.)))
            .child(Button::new("filter-audit").label(t("audit.applyFilters")).disabled(busy).on_click(cx.listener(|this, _, _, cx| this.apply_audit_filters(cx))))
            .child(Button::new("refresh-audit").label(t("common.refresh")).disabled(busy).on_click(cx.listener(|this, _, _, cx| this.refresh_audit(cx))));
        let log = panel(t("audit.label"), t("native.serverSettings.monitoring.recentAdministrativeActionsAndConnection")).child(form);
        let Some(audit) = &state.audit else { return log };
        let rows = audit.events.iter().map(|event| {
            let actor = event.actor_name.as_deref().or(event.actor_id.as_deref()).unwrap_or(t("audit.server"));
            let target = event.target_name.as_deref().or(event.target_id.as_deref());
            div().flex().flex_col().gap(px(4.)).pb(px(8.)).border_b_1().border_color(border())
                .child(div().flex().flex_wrap().justify_between().gap(px(6.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(audit_action(&event.action)))
                    .child(ui::hint_text(local_date(event.created_at))))
                .child(ui::hint_text(match target { Some(target) => format!("{actor} → {target}"), None => actor.to_owned() }))
                .children(event.details.iter().flat_map(|details| details.iter()).map(|(key, value)| {
                    ui::hint_text(format!("{} · {}", words(key), detail(value)))
                }))
        });
        let page_button = |next: bool| {
            let mut cursors = state.cursors.clone();
            if next { cursors.extend(audit.next) } else { cursors.pop(); }
            let filters = state.filters.clone();
            Button::new(if next { "audit-older" } else { "audit-newer" }).label(if next { t("audit.older") } else { t("audit.newer") })
                .disabled(busy || if next { audit.next.is_none() } else { state.cursors.is_empty() })
                .on_click(cx.listener(move |this, _, _, cx| this.load_audit(cursors.clone(), filters.clone(), cx)))
        };
        log.when(audit.events.is_empty(), |body| body.child(ui::hint_text(t("native.serverSettings.monitoring.noEventsMatchTheseFilters"))))
            .children(rows).child(actions().child(page_button(false)).child(page_button(true)))
    }
}

pub(super) fn local_date(timestamp: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(timestamp).map_or_else(|| t("native.serverSettings.monitoring.unknownDate").into(), |time| time.with_timezone(&Local).format("%d %b %Y %H:%M").to_string())
}

pub(super) fn bytes(value: u64) -> String {
    let mut scaled = value as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if scaled < 1_024. || unit == "TiB" {
            return if unit == "B" { format!("{value} B") } else { format!("{scaled:.1} {unit}") };
        }
        scaled /= 1_024.;
    }
    unreachable!()
}

fn bitrate(value: f64) -> String {
    if value >= 1_000_000. { format!("{:.1} Mbps", value / 1_000_000.) } else { format!("{:.1} kbps", value / 1_000.) }
}

fn ratio(used: f64, limit: f64) -> f32 {
    if limit > 0. { (used / limit) as f32 } else { 0. }
}

fn stats<const N: usize>(values: [(&'static str, String); N]) -> Div {
    div().flex().flex_wrap().gap(px(18.)).children(values.into_iter().map(|(label, value)| {
        div().flex_1().min_w(px(100.)).child(ui::hint_text(label))
            .child(div().text_size(text_heading()).font_weight(FontWeight::SEMIBOLD).child(value))
    }))
}

fn meter(label: &str, used: String, limit: String, value: f32) -> Div {
    div().flex().flex_col().gap(px(4.)).text_size(text_small())
        .child(div().flex().flex_wrap().justify_between().gap(px(6.)).child(label.to_owned()).child(ui::hint_text(t_with("metrics.usedOf", &[("used", &used), ("limit", &limit)]))))
        .child(Progress(value))
}

fn storage_meter(label: &str, budget: &StorageBudget) -> Div {
    meter(label, bytes(budget.used), bytes(budget.limit), ratio(budget.used as f64, budget.limit as f64))
}

fn words(text: &str) -> String {
    let mut label = String::with_capacity(text.len());
    for (index, character) in text.chars().enumerate() {
        if index == 0 {
            label.extend(character.to_uppercase());
        } else if character.is_ascii_uppercase() {
            label.push(' ');
            label.push(character.to_ascii_lowercase());
        } else {
            label.push(if character == '_' || character == '.' { ' ' } else { character });
        }
    }
    label
}

fn detail(value: &Value) -> String {
    match value {
        Value::Null => "—".into(),
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(detail).collect::<Vec<_>>().join(", "),
        Value::Bool(value) => if *value { t("common.yes") } else { t("common.no") }.into(),
        other => other.to_string(),
    }
}

fn audit_action(action: &str) -> String {
    match action {
        "server.motd_changed" => t("native.serverSettings.monitoring.changedMessageOfDay").into(),
        "server.default_role_changed" => t("native.serverSettings.monitoring.changedDefaultRole").into(),
        "server.voice_quality_changed" => t("native.serverSettings.monitoring.changedDefaultVoiceQuality").into(),
        "server.afk_timeout_changed" => t("native.serverSettings.monitoring.changedAfkTimeout").into(),
        "moderation.ban" => t("native.serverSettings.monitoring.bannedUser").into(),
        "moderation.unban" => t("native.serverSettings.monitoring.unbannedUser").into(),
        other => words(other),
    }
}
