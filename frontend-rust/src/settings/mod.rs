//! `routes/settings/*`: the settings navigation and every settings page, built from
//! [`crate::components`]. Each page lives in its own file; this one holds the shell around them.

mod account;
mod audio;
mod chat;
mod general;
mod notifications;
mod screen_sharing;
mod shortcuts;

use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, IntoElement, SharedString, Stateful};

use crate::app::{KoreroApp, Route, SettingsPage};
use crate::components::{icon, Field, Select};
use crate::state::prefs::{Choice, Preferences};
use crate::theme::*;

const NAV: &[(SettingsPage, &str, &str)] = &[
    (SettingsPage::General, "General", "settings"),
    (SettingsPage::Appearance, "Appearance", "palette"),
    (SettingsPage::Chat, "Chat", "message-circle"),
    (SettingsPage::Audio, "Audio", "headphones"),
    (SettingsPage::ScreenSharing, "Screen sharing", "monitor-up"),
    (SettingsPage::Shortcuts, "Shortcuts", "keyboard"),
    (SettingsPage::Account, "Account", "user-round"),
    (SettingsPage::Notifications, "Notifications", "bell"),
    (SettingsPage::Speech, "Speech", "audio-lines"),
    (SettingsPage::Update, "Update", "arrow-down-to-line"),
];

const GITHUB_URL: &str = "https://github.com/WardPearce/korero";

/// `.settings-nav a`
fn nav_link(id: impl Into<gpui::ElementId>, icon_name: &str, label: &str, current: bool, muted_text: bool) -> Stateful<Div> {
    let color = if muted_text { muted_foreground() } else { foreground() };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(space::MD)
        .min_h(sizes::ROW_HEIGHT)
        .px(space::MD)
        .py(space::SM)
        .rounded(radius_md())
        .border_1()
        .border_color(if current { primary() } else { gpui::transparent_black() })
        .when(current, |this| this.bg(control_selected()).font_weight(FontWeight::BOLD))
        .text_size(text_small())
        .text_color(color)
        .cursor_pointer()
        .hover(|s| s.bg(control_hover()).border_color(border()))
        .child(icon(icon_name, 16., color))
        .child(label.to_string())
}

impl KoreroApp {
    pub fn render_settings(&mut self, page: SettingsPage, custom_title_bar: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let nav = div()
            .id("settings-nav")
            .flex()
            .flex_col()
            .flex_none()
            .gap(space::XS)
            .w(px(176.))
            .h_full()
            .overflow_y_scroll()
            .px(space::MD)
            .py(space::LG)
            .bg(muted())
            .border_r_1()
            .border_color(border())
            .child(nav_link("settings-back", "arrow-left", "Back", false, true).on_click(cx.listener(|this, _, _, cx| this.go(Route::Workspace, cx))))
            .children(NAV.iter().map(|&(target, label, icon)| {
                nav_link(SharedString::from(format!("nav-{label}")), icon, label, target == page, false)
                    .on_click(cx.listener(move |this, _, _, cx| this.go(Route::Settings(target), cx)))
            }))
            .child(nav_link("nav-github", "github", "GitHub", false, false).on_click(|_, _, cx| cx.open_url(GITHUB_URL)));

        let pane: AnyElement = match page {
            SettingsPage::General => self.general_page(cx).into_any_element(),
            SettingsPage::Appearance => self.appearance_page(custom_title_bar, cx).into_any_element(),
            SettingsPage::Chat => self.chat_page(cx).into_any_element(),
            SettingsPage::Audio => self.audio_page(cx).into_any_element(),
            SettingsPage::ScreenSharing => self.screen_sharing_page(cx).into_any_element(),
            SettingsPage::Shortcuts => self.shortcuts_page(cx).into_any_element(),
            SettingsPage::Account => self.account_page(cx),
            SettingsPage::Notifications => self.notifications_page(cx).into_any_element(),
            SettingsPage::Speech => self.speech_page(cx).into_any_element(),
            SettingsPage::Update => self.update_page(cx).into_any_element(),
        };

        // While connected, the voice toolbar sits across the top of the settings shell.
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .when(self.voice_channel.is_some(), |this| this.child(self.voice_toolbar(cx).bg(muted())))
            .child(div().flex().flex_1().min_h_0().child(nav).child(pane))
    }

    /// Changes the device preferences and saves them.
    pub fn update_prefs(&mut self, edit: impl FnOnce(&mut Preferences), cx: &mut Context<Self>) {
        edit(&mut self.prefs);
        if let Some(live) = self.live.as_mut() {
            live.profile.preferences = self.prefs.clone();
            if let Err(error) = live.save_profile() {
                live.notice = Some(format!("Couldn’t save your settings: {error}"));
            }
        }
        cx.notify();
    }

    /// A dropdown whose choice is kept for this run only, for settings the native client doesn't
    /// act on yet.
    pub fn choice_select(&self, id: SharedString, options: &'static [&'static str], default: usize, cx: &mut Context<Self>) -> Select {
        let selected = self.choices.get(&id).copied().unwrap_or(default);
        let key = id.clone();
        Select::new(id, options.iter().copied()).selected(Some(selected)).on_select(cx.listener(move |this, index: &usize, _, cx| {
            this.choices.insert(key.clone(), *index);
            cx.notify();
        }))
    }

    /// A labelled dropdown bound to one preference.
    pub fn pref_select<C: Choice>(
        &self,
        id: &'static str,
        label: &'static str,
        get: fn(&Preferences) -> C,
        set: fn(&mut Preferences, C),
        cx: &mut Context<Self>,
    ) -> Field {
        let current = get(&self.prefs);
        Field::new(
            label,
            Select::new(id, C::ALL.iter().map(|choice| choice.label()))
                .selected(Some(current.index()))
                .on_select(cx.listener(move |this, index: &usize, _, cx| {
                    let choice = C::ALL[*index];
                    this.update_prefs(|prefs| set(prefs, choice), cx);
                })),
        )
    }
}
