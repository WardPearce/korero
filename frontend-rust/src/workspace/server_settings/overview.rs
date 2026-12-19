use crate::i18n::t;
use gpui::{div, prelude::*, px, Context, Div};
use korero_client::administration::{ServerBanner, ServerPreferences};
use korero_client::{Error, Result};
use serde_json::{json, Map, Value};

use crate::app::KoreroApp;
use crate::components::{Button, Select};
use crate::theme::ui_gap;
use crate::ui;

use super::super::admin::panel;
use super::super::settings_support::{actions, bitrate_select, changed, image_url, number, SettingsScope};
use super::{ServerEditor, ServerField};

const PREFERENCES: &str = "/api/v1/admin/preferences";
const BANNER: &str = "/api/v1/admin/banner";

#[derive(Default)]
pub(super) struct Overview {
    saved: Option<ServerPreferences>,
    banner: Option<Option<String>>,
    default_role: String,
    bitrate: Option<u32>,
}

impl KoreroApp {
    pub(super) fn load_server_overview(&mut self, cx: &mut Context<Self>) {
        let Some(info) = self.focused_live().and_then(|server| server.info.as_ref()) else { return };
        let extended = info.extended_server_administration;
        let banner = info.banner_image_url.as_ref().map(|_| self.focused_snapshot().and_then(|snapshot| snapshot.banner_image_url.clone()));
        let Some(editor) = &mut self.server_editor else { return };

        if editor.overview.banner.is_none() {
            if let Some(banner) = banner {
                editor.overview.banner = Some(banner.clone());
                self.set_field(ServerField::Banner.into(), banner.unwrap_or_default());
            }
        }
        if extended && self.server_editor.as_ref().is_some_and(|editor| editor.overview.saved.is_none()) {
            self.run_settings(SettingsScope::Server, |session, _| async move { session.get_json(PREFERENCES).await },
                |app, preferences, _| app.apply_server_preferences(preferences), cx);
        }
    }

    fn apply_server_preferences(&mut self, preferences: ServerPreferences) {
        self.set_field(ServerField::Motd.into(), preferences.motd.clone());
        self.set_field(ServerField::Attachment.into(), preferences.max_attachment_mi_b.map(|value| value.to_string()).unwrap_or_default());
        self.set_field(ServerField::AfkTimeout.into(), preferences.afk_timeout_minutes.map(|value| value.to_string()).unwrap_or_default());
        if let Some(editor) = &mut self.server_editor {
            editor.overview.default_role.clone_from(&preferences.default_role);
            editor.overview.bitrate = preferences.default_audio_bitrate;
            editor.overview.saved = Some(preferences);
        }
    }

    fn overview_changes(&self, overview: &Overview) -> Result<(Map<String, Value>, Option<Value>)> {
        let mut preferences = Map::new();
        if let Some(saved) = &overview.saved {
            let motd = self.field_text(ServerField::Motd.into());
            // Sending the text only when it changes preserves the server's existing rich message
            // when another preference is updated.
            changed(&mut preferences, "motd", saved.motd.as_str(), motd.trim());
            if saved.can_set_default_role && saved.default_roles.contains(&overview.default_role) {
                changed(&mut preferences, "defaultRole", &saved.default_role, &overview.default_role);
            }
            if !saved.audio_bitrate_locked {
                changed(&mut preferences, "defaultAudioBitrate", saved.default_audio_bitrate, overview.bitrate);
            }
            if let Some(limit) = saved.max_supported_attachment_mi_b {
                let size = number(&self.field_text(ServerField::Attachment.into()), t("native.serverSettings.overview.attachmentLimit"), 1..=limit)?
                    .ok_or_else(|| Error::Protocol(t("native.serverSettings.overview.enterAttachmentLimit").into()))?;
                changed(&mut preferences, "maxAttachmentMiB", saved.max_attachment_mi_b, Some(size));
            }
            if saved.afk_timeout_minutes.is_some() {
                let minutes = number(&self.field_text(ServerField::AfkTimeout.into()), t("native.serverSettings.overview.afkTimeout"), 0..=saved.max_afk_timeout_minutes.unwrap_or(1_440))?
                    .ok_or_else(|| Error::Protocol(t("native.serverSettings.overview.enterAfkTimeout").into()))?;
                changed(&mut preferences, "afkTimeoutMinutes", saved.afk_timeout_minutes, Some(minutes));
            }
        }

        let mut banner = None;
        if let Some(saved) = &overview.banner {
            let draft = self.field_text(ServerField::Banner.into());
            let url = image_url(&draft)?;
            if url != saved.as_deref() {
                banner = Some(json!({ "bannerImageUrl": url }));
            }
        }
        Ok((preferences, banner))
    }

    pub(super) fn save_server_overview(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.server_editor else { return };
        let (preferences, banner) = match self.overview_changes(&editor.overview) {
            Ok(changes) => changes,
            Err(error) => return self.settings_error(SettingsScope::Server, error, cx),
        };
        if preferences.is_empty() && banner.is_none() {
            return;
        }
        self.run_settings(SettingsScope::Server, move |session, _| async move {
            let preferences = if preferences.is_empty() { None } else {
                Some(session.patch_json::<ServerPreferences>(PREFERENCES, &Value::Object(preferences)).await?)
            };
            let banner = match banner {
                Some(body) => session.patch_json::<ServerBanner>(BANNER, &body).await.map(Some),
                None => Ok(None),
            };
            Ok((preferences, banner))
        }, |app, (preferences, banner), cx| {
            if let Some(preferences) = preferences {
                app.apply_server_preferences(preferences);
            }
            match banner {
                Ok(banner) => {
                    if let Some(banner) = banner {
                        app.set_field(ServerField::Banner.into(), banner.banner_image_url.clone().unwrap_or_default());
                        app.server_editor.as_mut().unwrap().overview.banner = Some(banner.banner_image_url);
                    }
                    app.server_editor.as_mut().unwrap().action.notice = Some(t("admin.saved").into());
                }
                Err(error) => app.settings_error(SettingsScope::Server, error, cx),
            }
        }, cx);
    }

    pub(super) fn server_overview(&self, editor: &ServerEditor, cx: &mut Context<Self>) -> Div {
        let overview = &editor.overview;
        let busy = editor.action.busy();
        let extended = self.focused_live().and_then(|server| server.info.as_ref()).is_some_and(|info| info.extended_server_administration);
        let changed = self.overview_changes(overview).map_or(true, |(preferences, banner)| !preferences.is_empty() || banner.is_some());
        div().flex().flex_col().gap(ui_gap())
            .when(extended && overview.saved.is_none() && !busy, |body| body.child(
                Button::new("load-server-preferences").label(t("native.serverSettings.overview.loadSettings")).on_click(cx.listener(|this, _, _, cx| this.load_server_overview(cx))),
            ))
            .when_some(overview.saved.as_ref(), |body, saved| body
                .child(self.server_general_panel(overview, saved, busy, cx))
                .child(self.server_voice_panel(overview, saved, busy, cx)))
            .when(overview.banner.is_some(), |body| body.child(panel(t("settings.nav.appearance"), t("admin.appearanceHint"))
                .child(ui::field(t("native.serverSettings.overview.serverBannerUrl"), self.settings_input(ServerField::Banner.into(), "https://example.com/banner.jpg", busy, cx)))
                .child(ui::hint_text(t("admin.bannerClear")))))
            .when(overview.saved.is_some() || overview.banner.is_some(), |body| body.child(actions().child(
                Button::new("admin-save").primary().label(t("admin.saveSettings")).disabled(busy || !changed)
                    .on_click(cx.listener(|this, _, _, cx| this.save_server_overview(cx))),
            )))
    }

    fn server_general_panel(&self, overview: &Overview, saved: &ServerPreferences, busy: bool, cx: &mut Context<Self>) -> Div {
        let mut roles = saved.default_roles.clone();
        if !roles.contains(&saved.default_role) {
            roles.push(saved.default_role.clone());
        }
        let select = Select::new("server-default-role", roles.iter().map(|role| {
            self.focused_snapshot().and_then(|snapshot| snapshot.role_name(role)).unwrap_or(t("native.serverSettings.overview.unknownRole")).to_string()
        }))
        .selected(roles.iter().position(|role| role == &overview.default_role))
        .disabled(busy || !saved.can_set_default_role || roles.len() < 2)
        .on_select(cx.listener(move |this, &index, _, cx| {
            if let Some(editor) = &mut this.server_editor {
                editor.overview.default_role.clone_from(&roles[index]);
                cx.notify();
            }
        }));
        panel(t("settings.nav.general"), t("native.serverSettings.overview.welcomeNewMembersAndChoose"))
            .child(ui::field(t("server.motd.label"), self.settings_textarea(ServerField::Motd.into(), t("native.serverSettings.overview.optionalWelcomeMessage"), busy, cx)))
            .when(saved.motd_html.as_ref().is_some_and(|html| !html.is_empty()), |body| {
                body.child(ui::hint_text(t("native.serverSettings.overview.editingThisMessageReplacesIts")))
            })
            .child(div().mt(px(2.)).child(ui::field(t("native.serverSettings.overview.defaultRole"), select)))
            .child(ui::hint_text(t("native.serverSettings.overview.thisRoleAppliesToNew")))
    }

    fn server_voice_panel(&self, overview: &Overview, saved: &ServerPreferences, busy: bool, cx: &mut Context<Self>) -> Div {
        let bitrate = bitrate_select("server-bitrate", t("audit.serverConfiguration"), saved.configured_audio_bitrate,
            saved.default_audio_bitrate, overview.bitrate.filter(|_| !saved.audio_bitrate_locked), busy || saved.audio_bitrate_locked,
            |app, value| {
                if let Some(editor) = &mut app.server_editor {
                    editor.overview.bitrate = value;
                }
            }, cx);
        panel(t("admin.voiceAndChat"), t("native.serverSettings.overview.defaultsForVoiceQualityMessages"))
            .child(ui::field(t("admin.defaultBitrate"), bitrate))
            .child(ui::hint_text(if saved.audio_bitrate_locked { t("native.serverSettings.overview.voiceBitrateIsManagedBy") } else { t("admin.bitrateInherit") }))
            .when(saved.max_supported_attachment_mi_b.is_some(), |body| body.child(ui::field(t("native.serverSettings.overview.maximumAttachmentSizeMib"),
                self.settings_input(ServerField::Attachment.into(), "", busy, cx))))
            .when(saved.afk_timeout_minutes.is_some(), |body| body
                .child(ui::field(t("native.serverSettings.overview.afkTimeoutMinutes"), self.settings_input(ServerField::AfkTimeout.into(), "", busy, cx)))
                .child(ui::hint_text(t("native.serverSettings.overview.inactiveVoiceMembersAreMarked"))))
    }
}
