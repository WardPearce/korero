//! The root view: holds navigation state and lays out the shell (`.shell` in `app.css`).
//!
//! In live mode (the default) the server rail, channel tree, members, voice channel and presence
//! come from real servers through `state`. With `--demo` or `--view`, everything shows the sample
//! data from `data.rs` and nothing connects.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, Bounds, Context, CursorStyle, Div, ElementId, FocusHandle,
    IntoElement, KeyDownEvent, MouseButton, MouseMoveEvent, Pixels, Render, SharedString, Stateful, Subscription, Window,
    WindowAppearance,
};

use crate::appearance::Appearance;
use crate::data::{self, Channel, Message};
use crate::theme::{self, *};
use crate::ui;

pub const RAIL_WIDTH: f32 = 230.;
pub const CHANNEL_WIDTH: f32 = 366.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Workspace,
    Settings(SettingsPage),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Appearance,
    Chat,
    Audio,
    Shortcuts,
    Account,
    Identity,
    Notifications,
    Speech,
    Update,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoomView {
    Chat,
    ServerSettings,
    ChannelSettings(usize),
    Contact(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AdminTab {
    Overview,
    Users,
    Roles,
    Metrics,
    Audit,
    Invitations,
    Emojis,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChannelTab {
    Overview,
    Roles,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Modal {
    Connect,
    CreateChannel,
    JoinPassword(usize),
    DeleteChannel(usize),
    SignIn,
    AfkMessage,
    SafetyCode,
    DeleteTheme,
    /// Create or import the local identity used to sign in to servers.
    LocalIdentity,
    /// Confirm revoking a session on the Account page.
    RevokeSession,
}

/// Which built-in themes the gallery shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThemeFilter {
    All,
    Dark,
    Light,
    Playful,
}

/// A text field that can take keyboard input.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TextField {
    ThemeName,
    ThemeColor(usize),
    ServerAddress,
    SetupToken,
    ServerPassword,
    InvitationCode,
    AccountProvider,
    AccountUsername,
    AccountPassword,
    DisplayName,
    IdentityBackup,
    IdentityPassphrase,
    ChannelPassword,
    AfkMessage,
    /// The display name on the Account page.
    ProfileName,
}

impl TextField {
    /// Form fields keep their text in `KoreroApp::form`; the theme editor fields edit the draft.
    pub fn is_form(self) -> bool {
        !matches!(self, TextField::ThemeName | TextField::ThemeColor(_))
    }

    /// Shown as dots.
    pub fn is_secret(self) -> bool {
        matches!(self, TextField::SetupToken | TextField::ServerPassword | TextField::InvitationCode | TextField::AccountPassword | TextField::IdentityPassphrase | TextField::ChannelPassword)
    }

    pub fn max_len(self) -> usize {
        match self {
            TextField::ThemeName => MAX_NAME_LENGTH,
            TextField::ThemeColor(_) => 7,
            TextField::IdentityBackup => 1024,
            TextField::ServerAddress => 512,
            TextField::AccountUsername | TextField::DisplayName => 32,
            TextField::AccountPassword => 256,
            TextField::AfkMessage => 120,
            TextField::ProfileName => 80,
            _ => 128,
        }
    }
}

/// A slider that can be dragged.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum SliderKind {
    GlassIntensity,
    ThemeRadius,
    ThemeTextSize,
}

impl SliderKind {
    /// `(min, max, step)`
    pub fn range(self) -> (f32, f32, f32) {
        match self {
            SliderKind::GlassIntensity => (GLASS_MIN as f32, GLASS_MAX as f32, 5.),
            SliderKind::ThemeRadius => (0., 24., 1.),
            SliderKind::ThemeTextSize => (90., 130., 1.),
        }
    }
}

/// The theme being created or edited on the Appearance page.
pub struct ThemeEditor {
    /// The custom theme being edited, or `None` for a new one.
    pub editing_id: Option<String>,
    pub draft: Theme,
    /// Hex text for each colour field, which may be mid-edit and not yet valid.
    pub hex: [String; 14],
}

impl ThemeEditor {
    pub fn new(theme: &Theme, editing_id: Option<String>) -> Self {
        ThemeEditor { editing_id, draft: theme.clone(), hex: theme.colors.map(format_hex) }
    }
}

/// A one-line message under the current theme card.
pub enum Status {
    Info(String),
    Error(String),
}

pub struct KoreroApp {
    pub route: Route,
    pub room_view: RoomView,
    pub admin_tab: AdminTab,
    pub channel_tab: ChannelTab,
    pub modal: Option<Modal>,

    pub focused_server: usize,
    pub selected_channel: usize,
    pub voice_channel: Option<usize>,
    pub collapsed: HashSet<usize>,
    pub contacts_open: bool,
    pub channel_search_open: bool,

    pub muted: bool,
    pub deafened: bool,
    pub afk: bool,

    /// Checkbox state, keyed by a stable name. Purely visual.
    pub checks: HashSet<&'static str>,

    pub appearance: Appearance,
    pub theme_filter: ThemeFilter,
    pub theme_editor: Option<ThemeEditor>,
    pub preview_in_app: bool,
    pub appearance_status: Option<Status>,
    pub system_dark: bool,

    pub focus: FocusHandle,
    pub active_field: Option<TextField>,
    /// The field whose whole text is selected (Ctrl+A). Typing or Backspace replaces it.
    pub selected_all: Option<TextField>,
    pub dragging: Option<SliderKind>,
    pub slider_bounds: HashMap<SliderKind, Rc<Cell<Bounds<Pixels>>>>,
    _subscriptions: Vec<Subscription>,

    pub channels: Vec<Channel>,
    pub messages: Vec<Message>,
    pub direct_messages: Vec<Message>,

    /// Live servers and sessions. `None` in demo mode, where nothing connects.
    pub live: Option<crate::state::Live>,
    /// Text typed into form fields.
    pub form: HashMap<TextField, String>,
    /// Secret fields whose text is shown, toggled by their eye button (`PasswordField`).
    pub revealed: HashSet<TextField>,
}

impl KoreroApp {
    pub fn new(demo: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let checks = [
            "chat.avatars",
            "chat.timestamps",
            "chat.group",
            "chat.preview",
            "chat.typing",
            "notify.allow",
            "notify.pokes",
            "notify.mentions",
            "notify.dms",
            "notify.pokes.sound",
            "notify.mentions.sound",
            "notify.dms.sound",
            "audio.noise",
            "audio.echo",
            "audio.agc",
            "update.auto",
            "speech.enable",
            "connect.remember",
            "admin.mentionable",
        ];
        let mut app = Self {
            route: Route::Workspace,
            room_view: RoomView::Chat,
            admin_tab: AdminTab::Overview,
            channel_tab: ChannelTab::Overview,
            modal: None,
            focused_server: 0,
            selected_channel: 0,
            voice_channel: demo.then_some(0),
            collapsed: HashSet::new(),
            contacts_open: true,
            channel_search_open: false,
            muted: false,
            deafened: false,
            afk: false,
            checks: checks.into_iter().collect(),
            appearance: Appearance::load(),
            theme_filter: ThemeFilter::All,
            theme_editor: None,
            preview_in_app: false,
            appearance_status: None,
            system_dark: is_dark_appearance(window.appearance()),
            focus: cx.focus_handle(),
            active_field: None,
            selected_all: None,
            dragging: None,
            slider_bounds: HashMap::new(),
            // Re-render when the system switches between light and dark, for "Match device".
            _subscriptions: vec![cx.observe_window_appearance(window, |this, window, cx| {
                this.system_dark = is_dark_appearance(window.appearance());
                cx.notify();
            })],
            channels: if demo { data::channels() } else { Vec::new() },
            messages: data::messages(),
            direct_messages: data::direct_messages(),
            live: None,
            // `defaultAccountProvider` in the web client.
            form: HashMap::from([(TextField::AccountProvider, "account.korero.chat".to_owned())]),
            revealed: HashSet::new(),
        };
        if !demo {
            let live = crate::state::Live::load();
            if live.identity.is_none() {
                app.modal = Some(Modal::SignIn);
            }
            app.live = Some(live);
            // Say goodbye to each server on quit so it frees the voice seat immediately instead
            // of waiting for the idle timeout. GPUI gives quit handlers 100ms.
            app._subscriptions.push(cx.on_app_quit(|this, _| this.close_all_sessions()));
            // Reconnect the first saved server, as the web client does on launch.
            if app.live.as_ref().is_some_and(|live| !live.servers.is_empty()) {
                app.focus_server(0, cx);
            }
        }
        app
    }

    /// Jump straight to a page or dialog, for `--view <name>` on the command line.
    pub fn open_view(&mut self, name: &str) -> bool {
        let settings = |page| Route::Settings(page);
        match name {
            "chat" => {}
            "server-settings" | "admin-overview" => self.room_view = RoomView::ServerSettings,
            "admin-users" => (self.room_view, self.admin_tab) = (RoomView::ServerSettings, AdminTab::Users),
            "admin-roles" => (self.room_view, self.admin_tab) = (RoomView::ServerSettings, AdminTab::Roles),
            "admin-metrics" => (self.room_view, self.admin_tab) = (RoomView::ServerSettings, AdminTab::Metrics),
            "admin-audit" => (self.room_view, self.admin_tab) = (RoomView::ServerSettings, AdminTab::Audit),
            "admin-invitations" => (self.room_view, self.admin_tab) = (RoomView::ServerSettings, AdminTab::Invitations),
            "admin-emojis" => (self.room_view, self.admin_tab) = (RoomView::ServerSettings, AdminTab::Emojis),
            "channel-settings" => self.room_view = RoomView::ChannelSettings(1),
            "dm" => self.room_view = RoomView::Contact(0),
            "general" => self.route = settings(SettingsPage::General),
            "appearance" => self.route = settings(SettingsPage::Appearance),
            "theme-editor" => {
                self.route = settings(SettingsPage::Appearance);
                let mut draft = self.appearance.theme_for(self.system_dark).clone();
                draft.name = format!("My {}", draft.name).chars().take(MAX_NAME_LENGTH).collect();
                self.theme_editor = Some(ThemeEditor::new(&draft, None));
            }
            "chat-settings" => self.route = settings(SettingsPage::Chat),
            "audio" => self.route = settings(SettingsPage::Audio),
            "shortcuts" => self.route = settings(SettingsPage::Shortcuts),
            "account" => self.route = settings(SettingsPage::Account),
            "identity" => self.route = settings(SettingsPage::Identity),
            "notifications" => self.route = settings(SettingsPage::Notifications),
            "speech" => self.route = settings(SettingsPage::Speech),
            "update" => self.route = settings(SettingsPage::Update),
            "sign-in" => self.modal = Some(Modal::SignIn),
            "connect" => self.modal = Some(Modal::Connect),
            "create-channel" => self.modal = Some(Modal::CreateChannel),
            "join-password" => self.modal = Some(Modal::JoinPassword(2)),
            "delete-channel" => self.modal = Some(Modal::DeleteChannel(2)),
            "afk" => self.modal = Some(Modal::AfkMessage),
            "safety-code" => (self.room_view, self.modal) = (RoomView::Contact(0), Some(Modal::SafetyCode)),
            _ => return false,
        }
        true
    }

    /// The theme on screen: the editor's draft while previewing it, otherwise the saved choice.
    pub fn shown_theme(&self) -> &Theme {
        match &self.theme_editor {
            Some(editor) if self.preview_in_app => &editor.draft,
            _ => self.appearance.theme_for(self.system_dark),
        }
    }

    /// Change the appearance preferences and save them, reporting `message` (or a save error).
    pub fn update_appearance(&mut self, message: Option<String>, edit: impl FnOnce(&mut Appearance), cx: &mut Context<Self>) {
        edit(&mut self.appearance);
        self.appearance_status = match self.appearance.save() {
            Ok(()) => message.map(Status::Info),
            Err(error) => Some(Status::Error(format!("Couldn’t save appearance settings: {error}"))),
        };
        cx.notify();
    }

    /// Where a slider's track was last laid out, so clicks and drags can map to a value.
    pub fn slider_bounds(&mut self, kind: SliderKind) -> Rc<Cell<Bounds<Pixels>>> {
        self.slider_bounds.entry(kind).or_default().clone()
    }

    /// Set a slider's value from a pointer position along its track.
    pub fn drag_slider(&mut self, kind: SliderKind, x: Pixels, cx: &mut Context<Self>) {
        let Some(bounds) = self.slider_bounds.get(&kind).map(|cell| cell.get()) else { return };
        if bounds.size.width <= px(0.) {
            return;
        }
        let (min, max, step) = kind.range();
        let fraction = ((x - bounds.origin.x) / bounds.size.width).clamp(0., 1.);
        let value = ((min + (max - min) * fraction) / step).round() * step;
        match kind {
            SliderKind::GlassIntensity => self.appearance.glass_intensity = value as u8,
            SliderKind::ThemeRadius => {
                if let Some(editor) = &mut self.theme_editor {
                    editor.draft.radius = value as u8;
                }
            }
            SliderKind::ThemeTextSize => {
                if let Some(editor) = &mut self.theme_editor {
                    editor.draft.text_size = value as u16;
                }
            }
        }
        cx.notify();
    }

    /// The text of a field that takes keyboard input.
    fn field_text_mut(&mut self, field: TextField) -> Option<&mut String> {
        if field.is_form() {
            return Some(self.form.entry(field).or_default());
        }
        let editor = self.theme_editor.as_mut()?;
        match field {
            TextField::ThemeName => Some(&mut editor.draft.name),
            TextField::ThemeColor(index) => Some(&mut editor.hex[index]),
            _ => None,
        }
    }

    /// Whether `field` has its whole text selected.
    pub fn is_selected_all(&self, field: TextField) -> bool {
        self.selected_all == Some(field) && self.active_field == Some(field)
    }

    /// Typing into the active text field: plain characters, Backspace, Enter, Escape, Tab,
    /// paste, and select all with copy and cut. Enter submits the dialog the field belongs to.
    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.active_field else { return };
        let keystroke = &event.keystroke;
        let command = keystroke.modifiers.control || keystroke.modifiers.platform;
        if command && matches!(keystroke.key.as_str(), "a" | "c" | "x") {
            let selected = self.is_selected_all(field);
            let text = self.field_text_mut(field).map(|text| text.clone()).unwrap_or_default();
            match keystroke.key.as_str() {
                "a" => self.selected_all = (!text.is_empty()).then_some(field),
                // Secrets stay out of the clipboard, as in a browser's password field.
                key if selected && !field.is_secret() => {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                    if key == "x" {
                        self.replace_selection(field);
                    }
                }
                _ => {}
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let paste = keystroke.key == "v" && command;
        let pasted = if paste {
            cx.read_from_clipboard().and_then(|item| item.text()).map(|text| text.chars().filter(|c| !c.is_control()).collect::<String>())
        } else {
            None
        };
        if self.is_selected_all(field) {
            let replaces = keystroke.key == "backspace" || pasted.is_some() || (keystroke.key_char.is_some() && !command);
            if replaces {
                self.replace_selection(field);
                if keystroke.key == "backspace" {
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
            } else if !keystroke.modifiers.modified() {
                self.selected_all = None;
            }
        }
        if field.is_form() {
            let text = self.form.entry(field).or_default();
            match keystroke.key.as_str() {
                "backspace" => {
                    text.pop();
                }
                "escape" | "tab" => self.active_field = None,
                "enter" => {
                    self.active_field = None;
                    self.submit_field(field, cx);
                }
                _ => {
                    let typed = pasted.or_else(|| keystroke.key_char.clone().filter(|_| !keystroke.modifiers.control && !keystroke.modifiers.platform));
                    match typed {
                        Some(typed) if !typed.is_empty() => {
                            let room = field.max_len().saturating_sub(text.chars().count());
                            text.extend(typed.chars().take(room));
                        }
                        _ => return,
                    }
                }
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let Some(editor) = &mut self.theme_editor else {
            self.active_field = None;
            return;
        };
        let text = match field {
            TextField::ThemeName => &mut editor.draft.name,
            TextField::ThemeColor(index) => &mut editor.hex[index],
            _ => return,
        };
        let limit = field.max_len();
        match keystroke.key.as_str() {
            "backspace" => {
                text.pop();
            }
            "enter" | "escape" | "tab" => self.active_field = None,
            _ => {
                let typed = pasted.or_else(|| keystroke.key_char.clone().filter(|_| !keystroke.modifiers.control && !keystroke.modifiers.platform));
                match typed {
                    Some(typed)
                        if text.chars().count() + typed.chars().count() <= limit
                            && (field == TextField::ThemeName || typed.chars().all(|ch| ch == '#' || ch.is_ascii_hexdigit())) =>
                    {
                        text.push_str(&typed)
                    }
                    _ => return,
                }
            }
        }
        if let TextField::ThemeColor(index) = field {
            let hex = &editor.hex[index];
            let normalized = if hex.starts_with('#') { hex.clone() } else { format!("#{hex}") };
            if let Some(color) = parse_hex(&normalized) {
                editor.draft.colors[index] = color;
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Deletes the selected text: the whole field, since that's the only selection there is.
    fn replace_selection(&mut self, field: TextField) {
        self.selected_all = None;
        if let Some(text) = self.field_text_mut(field) {
            text.clear();
        }
    }

    /// Enter in a form field submits its dialog.
    fn submit_field(&mut self, field: TextField, cx: &mut Context<Self>) {
        match field {
            TextField::ServerAddress => self.connect_submit_address(cx),
            TextField::SetupToken | TextField::ServerPassword | TextField::InvitationCode => self.connect_sign_in(cx),
            TextField::ChannelPassword => {
                if let Some(Modal::JoinPassword(id)) = self.modal {
                    let password = self.field_text(TextField::ChannelPassword);
                    self.join_voice(id, Some(password), cx);
                }
            }
            TextField::AfkMessage => self.save_afk_message(cx),
            TextField::DisplayName | TextField::IdentityBackup | TextField::IdentityPassphrase => self.submit_local_identity(cx),
            TextField::AccountProvider | TextField::AccountUsername | TextField::AccountPassword => self.hosted_unavailable(cx),
            TextField::ProfileName => self.save_display_name(cx),
            _ => {}
        }
    }

    /// A text input bound to a form field: click to type, dots for secrets.
    pub fn form_input(&self, field: TextField, id: impl Into<gpui::ElementId>, placeholder: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let value = self.form.get(&field).map(String::as_str).unwrap_or("");
        let shown = if field.is_secret() && !self.revealed.contains(&field) { "•".repeat(value.chars().count()) } else { value.to_owned() };
        ui::text_input(id, &shown, placeholder, self.active_field == Some(field), self.is_selected_all(field)).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                this.active_field = Some(field);
                this.selected_all = None;
                window.focus(&this.focus);
                cx.stop_propagation();
                cx.notify();
            }),
        )
    }

    /// `PasswordField`: the input with a separate show/hide button beside it.
    pub fn form_password(&self, field: TextField, id: &'static str, cx: &mut Context<Self>) -> Div {
        let visible = self.revealed.contains(&field);
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(self.form_input(field, id, "", cx).flex_1())
            .child(ui::icon_button(ElementId::Name(format!("{id}-reveal").into()), if visible { "eye-off" } else { "eye" }).on_click(cx.listener(
                move |this, _, _, cx| {
                    if !this.revealed.remove(&field) {
                        this.revealed.insert(field);
                    }
                    cx.notify();
                },
            )))
    }

    pub fn channel(&self, id: usize) -> &Channel {
        &self.channels[id]
    }

    /// A checkbox whose ticked state lives in `self.checks`.
    pub fn check(&self, key: &'static str, label: impl Into<SharedString>, cx: &mut Context<Self>) -> Stateful<Div> {
        ui::checkbox(ElementId::Name(key.into()), label, self.checks.contains(key)).on_click(cx.listener(move |this, _, _, cx| {
            if !this.checks.remove(key) {
                this.checks.insert(key);
            }
            if key.starts_with("audio.") {
                this.apply_voice_settings();
            }
            cx.notify();
        }))
    }

    pub fn open_modal(&mut self, modal: Modal, cx: &mut Context<Self>) {
        self.modal = Some(modal);
        cx.notify();
    }

    pub fn close_modal(&mut self, cx: &mut Context<Self>) {
        if self.modal == Some(Modal::RevokeSession) {
            if let Some(live) = self.live.as_mut() {
                live.account.revoke = None;
            }
        }
        self.modal = None;
        cx.notify();
    }

    pub fn go(&mut self, route: Route, cx: &mut Context<Self>) {
        self.route = route;
        cx.notify();
    }

    pub fn show_room(&mut self, view: RoomView, cx: &mut Context<Self>) {
        self.route = Route::Workspace;
        self.room_view = view;
        cx.notify();
    }
}

fn is_dark_appearance(appearance: WindowAppearance) -> bool {
    matches!(appearance, WindowAppearance::Dark | WindowAppearance::VibrantDark)
}

/// The coloured glow behind frosted-glass panels (`--glass-backdrop` in app.css). GPUI has no
/// radial gradients, so two linear washes approximate the primary and secondary glows.
fn glass_backdrop() -> Div {
    let wash = |angle: f32, color: gpui::Hsla, strength: f32| {
        div().absolute().inset_0().bg(linear_gradient(
            angle,
            linear_color_stop(color.opacity(strength), 0.),
            linear_color_stop(color.opacity(0.), 0.65),
        ))
    };
    div()
        .absolute()
        .inset_0()
        .child(wash(135., primary(), 0.3))
        .child(wash(315., theme::mix(primary(), 0.6, secondary()), 0.22))
}

/// `.pane-divider`: the 6px resize handle between panes (resizing itself isn't wired up).
pub fn pane_divider() -> Div {
    div()
        .w(px(6.))
        .h_full()
        .flex_none()
        .bg(border())
        .cursor(CursorStyle::ResizeLeftRight)
        .hover(|s| s.bg(foreground()))
}

impl Render for KoreroApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::apply(self.shown_theme(), self.appearance.glass());

        let contact_open = matches!(self.room_view, RoomView::Contact(_)) && self.route == Route::Workspace;

        let shell = div()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(self.render_rail(cx))
            .child(pane_divider());

        let shell = match self.route {
            Route::Workspace if contact_open => shell.child(self.render_room(cx)),
            Route::Workspace => shell
                .child(self.render_channel_pane(cx))
                .child(pane_divider())
                .child(self.render_room(cx)),
            Route::Settings(page) => shell.child(self.render_settings(page, cx)),
        };

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_family(FONT_FAMILY)
            .text_size(text_body())
            .line_height(line_height())
            .bg(background())
            .text_color(foreground())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            // Clicking anywhere ends text editing; a field's own click handler starts it again.
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.active_field.take().is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let Some(kind) = this.dragging else { return };
                if event.pressed_button == Some(MouseButton::Left) {
                    this.drag_slider(kind, event.position.x, cx);
                } else {
                    // The button was released outside the window.
                    this.dragging = None;
                    if kind == SliderKind::GlassIntensity {
                        this.update_appearance(None, |_| {}, cx);
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                // The glass slider saves when released, like the web client's `change` event.
                if this.dragging.take() == Some(SliderKind::GlassIntensity) {
                    this.update_appearance(None, |_| {}, cx);
                }
            }))
            .when(theme::glass_enabled(), |this| this.child(glass_backdrop()))
            .child(shell)
            .when_some(self.modal, |this, modal| this.child(self.render_modal(modal, cx)))
    }
}
