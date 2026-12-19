//! Shared controls and request lifetime for workspace settings.

use crate::i18n::{t, t_with};
use std::future::Future;
use std::ops::RangeInclusive;

use gpui::{div, prelude::*, px, AnyElement, Context, Div, MouseButton};
use korero_client::{Error, Phase, Result, SessionHandle};
use serde::Serialize;
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::app::{KoreroApp, TextField};
use crate::components::Select;
use crate::state::runtime::run;
use crate::theme::{primary, text_small};
use crate::ui;

/// Translation keys for each ban length, with its length in seconds.
pub(super) const BAN_LENGTHS: &[(&str, Option<u64>)] = &[
    ("native.settingsSupport.neverExpires", None), ("ban.duration.hour1", Some(3_600)), ("ban.duration.hours24", Some(86_400)),
    ("ban.duration.days7", Some(604_800)), ("ban.duration.days30", Some(2_592_000)), ("ban.duration.year1", Some(31_536_000)),
];

#[derive(Default)]
pub(crate) struct SettingsAction {
    request: Option<Uuid>,
    pub error: Option<String>,
    pub notice: Option<String>,
}

impl SettingsAction {
    pub fn busy(&self) -> bool {
        self.request.is_some()
    }

    pub fn feedback(&self) -> Option<Div> {
        (self.error.is_some() || self.notice.is_some()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .children(self.error.iter().cloned().map(ui::form_error))
                .children(self.notice.iter().cloned().map(ui::form_status))
        })
    }
}

#[derive(Clone, Copy)]
pub(super) enum SettingsScope {
    Channel,
    DeleteChannel,
    ChannelOrder,
    Member,
    Server,
    Metrics,
}

impl KoreroApp {
    fn settings_action(&mut self, scope: SettingsScope) -> Option<&mut SettingsAction> {
        match scope {
            SettingsScope::Channel => self.channel_editor.as_mut().map(|editor| &mut editor.action),
            SettingsScope::DeleteChannel => Some(&mut self.channel_delete),
            SettingsScope::ChannelOrder => Some(&mut self.channel_order),
            SettingsScope::Member => Some(&mut self.members.action),
            SettingsScope::Server => self.server_editor.as_mut().map(|editor| &mut editor.action),
            SettingsScope::Metrics => self.server_editor.as_mut().map(|editor| &mut editor.metrics_action),
        }
    }

    pub(super) fn settings_error(&mut self, scope: SettingsScope, error: impl ToString, cx: &mut Context<Self>) {
        if let Some(action) = self.settings_action(scope) {
            action.error = Some(error.to_string());
            action.notice = None;
            cx.notify();
        }
    }

    /// The response belongs to the draft that started it, even if a different server or form
    /// has been opened in the meantime. WebSocket mutations also bind to the current generation.
    pub(super) fn run_settings<T, F>(
        &mut self,
        scope: SettingsScope,
        request: impl FnOnce(SessionHandle, u64) -> F,
        apply: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) where
        T: Send + 'static,
        F: Future<Output = Result<T>> + Send + 'static,
    {
        let connection = self.focused_live().and_then(|server| {
            let view = server.view.as_ref().filter(|view| view.phase == Phase::Online)?;
            Some((server.session.clone()?, view.generation))
        });
        let Some(action) = self.settings_action(scope) else { return };
        if action.busy() {
            return;
        }
        let Some((session, generation)) = connection else {
            self.settings_error(scope, t("native.settingsSupport.reconnectToThisServerTo"), cx);
            return;
        };

        let id = Uuid::new_v4();
        *action = SettingsAction { request: Some(id), ..Default::default() };
        self.active_field = None;
        self.selected_all = None;
        let origin = session.http().origin().clone();
        let task = run(request(session, generation));
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                let Some(action) = app.settings_action(scope).filter(|action| action.request == Some(id)) else { return };
                action.request = None;
                if app.focused_live().is_none_or(|server| server.saved.origin != origin) {
                    return;
                }
                match result {
                    Ok(value) => apply(app, value, cx),
                    Err(error) => app.settings_error(scope, error, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn settings_input(&self, field: TextField, placeholder: &str, disabled: bool, cx: &Context<Self>) -> AnyElement {
        if disabled {
            let mut value = self.field_text(field);
            if field.is_secret() {
                value = "•".repeat(value.chars().count());
            }
            return ui::input(&value, placeholder).opacity(0.55).into_any_element();
        }
        self.form_input(field, format!("{field:?}"), placeholder, cx).into_any_element()
    }

    pub(super) fn settings_textarea(&self, field: TextField, placeholder: &str, disabled: bool, cx: &Context<Self>) -> AnyElement {
        let value = self.field_text(field);
        let active = self.active_field == Some(field) && !disabled;
        let area = ui::textarea(&value, placeholder, 2)
            .when(active, |area| area.border_color(primary()))
            .when(self.is_selected_all(field), |area| area.bg(primary().opacity(0.2)))
            .when(disabled, |area| area.opacity(0.55))
            .when(!disabled, |area| {
                area.cursor_text().on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                    this.active_field = Some(field);
                    this.selected_all = None;
                    window.focus(&this.focus, cx);
                    cx.stop_propagation();
                    cx.notify();
                }))
            });
        area.into_any_element()
    }
}

pub(super) fn changed<T: PartialEq + Serialize>(body: &mut Map<String, Value>, key: &str, saved: T, draft: T) {
    if saved != draft {
        body.insert(key.into(), json!(draft));
    }
}

pub(super) fn number(value: &str, label: &str, range: RangeInclusive<u64>) -> Result<Option<u64>> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    value.trim().parse().ok().filter(|value| range.contains(value)).map(Some).ok_or_else(|| {
        Error::Protocol(t_with("native.settingsSupport.mustBeWholeNumberFrom", &[("label", &label), ("value", &range.start()), ("value2", &range.end())]))
    })
}

pub(super) fn image_url(value: &str) -> Result<Option<&str>> {
    let url = value.trim();
    if url.is_empty() {
        return Ok(None);
    }
    if !korero_client::administration::valid_image_url(url) {
        return Err(Error::Protocol(t("native.settingsSupport.useHttpsImageUrl").into()));
    }
    Ok(Some(url))
}

pub(super) fn bitrate_select(
    id: &'static str,
    default_label: &str,
    default_bitrate: Option<u32>,
    saved: Option<u32>,
    selected: Option<u32>,
    disabled: bool,
    change: impl Fn(&mut KoreroApp, Option<u32>) + 'static,
    cx: &mut Context<KoreroApp>,
) -> Select {
    let mut rates = vec![None, Some(32_000), Some(64_000), Some(128_000)];
    if !rates.contains(&saved) {
        rates.push(saved);
    }
    let rate_label = |bitrate| format!("{} kbps", bitrate as f64 / 1_000.);
    let default = default_bitrate.map_or_else(|| default_label.to_owned(), |rate| format!("{default_label} ({})", rate_label(rate)));
    let labels = rates.iter().map(|rate| rate.map_or_else(|| default.clone(), rate_label));
    Select::new(id, labels)
        .selected(rates.iter().position(|&rate| rate == selected))
        .disabled(disabled)
        .on_select(cx.listener(move |this, &index, _, cx| {
            change(this, rates[index]);
            cx.notify();
        }))
}

pub(super) fn actions() -> Div {
    div().flex().flex_wrap().items_center().justify_end().gap(px(8.)).text_size(text_small())
}

/// Permission keys are used on the wire; `permissions.<key>` labels each one. Grouping follows
/// `permissions.ts`, with each group's title as a translation key.
pub(super) const PERMISSIONS: &[(&str, &[&str])] = &[
    ("permissions.groups.accessAndVoice", &[
        "join", "bypassChannelPassword", "speak",
        "shareScreen", "useCamera", "whisper",
    ]),
    ("permissions.groups.messaging", &[
        "text", "attachFiles", "sendDirectMessages",
        "deleteChannels", "pinMessages",
    ]),
    ("admin.groups.channels", &["createChannels", "editChannels", "removeChannels"]),
    ("permissions.groups.moderation", &["move", "mute", "grantTalkPower", "kick", "ban"]),
    ("permissions.groups.activities", &["startActivities", "joinActivities",
        "spectateActivities", "manageActivities"]),
    ("admin.groups.admin", &["manageRoles", "manageInvitations",
        "manageSettings", "manageEmojis", "viewAdmin"]),
];

/// The label for a permission key.
pub(super) fn permission_label(permission: &str) -> &'static str {
    t(&format!("permissions.{permission}"))
}
