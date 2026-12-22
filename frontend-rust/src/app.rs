//! The root view: holds navigation state and lays out the shell (`.shell` in `app.css`).
//!
//! In live mode (the default) the server rail, channel tree, members, voice channel and presence
//! come from real servers through `state`. With `--demo` or `--view`, everything shows the sample
//! data from `data.rs` and nothing connects.

use crate::i18n::t_with;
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
use crate::state::notifications::{preferences::{Sound, MAX_SPEED, MAX_SPOKEN_PHRASE, MAX_VOLUME, MIN_SPEED}, tone::MAX_CUE_LENGTH, Notifications};
use crate::theme::{self, *};
use crate::ui;
use crate::window_chrome;
use crate::workspace::{ChannelEditor, ChannelField, MemberUi, Pokes, ServerEditor, ServerField, SettingsAction};

/// A pane whose width is dragged with the divider on its right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pane {
    Rail,
    Channel,
}

/// A divider drag in progress: where the pointer and the pane's edge started.
#[derive(Clone, Copy, Debug)]
pub struct PaneDrag {
    pane: Pane,
    start_x: Pixels,
    start_width: f32,
}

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
    ScreenSharing,
    Shortcuts,
    Account,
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
    LiveContact,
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

/// Which voice toolbar dropdown is open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VoiceMenu {
    /// `QuickAudio` for the microphone.
    Input,
    /// `QuickAudio` for playback.
    Output,
    /// AFK message presets.
    Afk,
    /// Ask to talk with a message.
    Talk,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Modal {
    Connect,
    #[cfg(feature = "screen-share")]
    ScreenShare,
    /// Preview and start your camera (`ScreenSharing.svelte` with `source="camera"`).
    #[cfg(feature = "screen-share")]
    Camera,
    CreateChannel,
    JoinPassword(usize),
    DeleteChannel(usize),
    SignIn,
    DeviceLinkImport,
    DeviceLinkExport,
    RecoveryCode,
    AfkMessage,
    /// Ask a moderator for permission to talk, with an optional message.
    TalkRequest,
    SafetyCode,
    DeleteDirect,
    DeleteTheme,
    /// Create or import the local identity used to sign in to servers.
    LocalIdentity,
    /// Confirm revoking a session on the Account page.
    RevokeSession,
    CropPicture,
    /// Someone's playback volume (`MemberMenu`'s volume slider).
    MemberVolume,
    MemberAction,
    /// Poke someone with an optional message (`PokeDialog.svelte`).
    Poke,
    /// Confirms signing out of this device.
    SignOut,
    /// Confirms removing a server from the list.
    RemoveServer(usize),
    /// A server's address, certificate and connection state.
    ConnectionInfo(usize),
    ChatMedia,
    DeleteMessage,
    DeleteDemoMessage { index: usize, direct: bool },
    /// A newer release was found at launch (`UpdatePrompt.svelte`).
    UpdatePrompt,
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
    #[cfg(feature = "screen-share")]
    ScreenBitrate,
    #[cfg(feature = "screen-share")]
    CameraBitrate,
    ThemeName,
    ThemeColor(usize),
    ServerAddress,
    SetupToken,
    ServerPassword,
    InvitationCode,
    AccountProvider,
    AccountUsername,
    AccountPassword,
    AccountPasswordConfirmation,
    RecoveryCode,
    DeviceLinkPayload,
    DeviceLinkCode,
    DisplayName,
    IdentityBackup,
    IdentityPassphrase,
    ChannelPassword,
    Channel(ChannelField),
    Server(ServerField),
    AfkMessage,
    TalkMessage,
    /// The display name on the Account page.
    ProfileName,
    MemberName,
    MemberBadge,
    PokeMessage,
    /// The Account page's encrypted backup passphrase.
    ExportPassphrase,
    SoundPhrase(Sound),
    SoundCue(Sound),
    ChatSearch,
    DirectSearch,
    SafetyCode,
    /// The emoji picker's filter.
    EmojiSearch,
}

impl TextField {
    /// Form fields keep their text in `KoreroApp::form`; the theme editor fields edit the draft.
    pub fn is_form(self) -> bool {
        !matches!(self, TextField::ThemeName | TextField::ThemeColor(_))
    }

    /// Shown as dots.
    pub fn is_secret(self) -> bool {
        matches!(self, TextField::SetupToken | TextField::ServerPassword | TextField::InvitationCode | TextField::AccountPassword | TextField::AccountPasswordConfirmation | TextField::RecoveryCode | TextField::DeviceLinkCode | TextField::IdentityPassphrase | TextField::ChannelPassword | TextField::ExportPassphrase | TextField::Channel(ChannelField::Password))
    }

    fn multiline(self) -> bool {
        matches!(self, Self::Channel(ChannelField::Description) | Self::Server(ServerField::Motd))
    }

    pub fn max_len(self) -> usize {
        match self {
            TextField::ThemeName => MAX_NAME_LENGTH,
            TextField::ThemeColor(_) => 7,
            TextField::IdentityBackup => 1024,
            TextField::ServerAddress | TextField::AccountProvider => 512,
            TextField::AccountUsername | TextField::DisplayName => 32,
            TextField::AccountPassword | TextField::AccountPasswordConfirmation => 256,
            TextField::DeviceLinkPayload => korero_client::device_link::MAX_PAYLOAD_LENGTH,
            TextField::ServerPassword => 128,
            TextField::AfkMessage => 120,
            // `talkRequestMaxLength` in the backend protocol.
            TextField::TalkMessage => 100,
            TextField::ProfileName | TextField::MemberName => 80,
            TextField::MemberBadge => 32,
            // The open dialog trims drafts to the server's own limit.
            TextField::PokeMessage => 2_000,
            TextField::SoundPhrase(_) => MAX_SPOKEN_PHRASE,
            TextField::SoundCue(_) => MAX_CUE_LENGTH,
            TextField::Channel(field) => field.max_len(),
            TextField::Server(field) => field.max_len(),
            TextField::ChatSearch => 100,
            TextField::EmojiSearch => 40,
            _ => 128,
        }
    }
}

/// A slider that can be dragged.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SliderKind {
    #[cfg(feature = "screen-share")]
    ScreenVolume,
    PictureZoom,
    GlassIntensity,
    ThemeRadius,
    ThemeTextSize,
    InputLevel,
    OutputLevel,
    ActivityThreshold,
    ActivityHold,
    GateThreshold,
    GateAttenuation,
    GateHold,
    MemberVolume,
    NotificationVolume,
    SpeechSpeed,
}

impl SliderKind {
    /// `(min, max, step)`
    pub fn range(self) -> (f32, f32, f32) {
        match self {
            #[cfg(feature = "screen-share")]
            SliderKind::ScreenVolume => (0., 100., 1.),
            SliderKind::PictureZoom => (100., crate::state::picture::MAX_ZOOM as f32, 1.),
            SliderKind::GlassIntensity => (GLASS_MIN as f32, GLASS_MAX as f32, 5.),
            SliderKind::ThemeRadius => (0., 24., 1.),
            SliderKind::ThemeTextSize => (90., 130., 1.),
            SliderKind::InputLevel | SliderKind::OutputLevel => (0., 100., 1.),
            SliderKind::ActivityThreshold => (1., 100., 1.),
            SliderKind::ActivityHold | SliderKind::GateHold => (0., 1000., 10.),
            SliderKind::GateThreshold => (-80., -5., 1.),
            SliderKind::GateAttenuation => (0., 60., 1.),
            SliderKind::MemberVolume => (0., crate::state::audio_prefs::MAX_MEMBER_VOLUME as f32, 1.),
            SliderKind::NotificationVolume => (0., MAX_VOLUME as f32, 5.),
            SliderKind::SpeechSpeed => (MIN_SPEED, MAX_SPEED, 0.05),
        }
    }

    /// Audio sliders change voice while dragging and save when released.
    pub fn is_audio(self) -> bool {
        #[cfg(feature = "screen-share")]
        if self == SliderKind::ScreenVolume {
            return false;
        }
        !matches!(self, SliderKind::PictureZoom | SliderKind::GlassIntensity | SliderKind::ThemeRadius | SliderKind::ThemeTextSize | SliderKind::MemberVolume | SliderKind::NotificationVolume | SliderKind::SpeechSpeed)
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
    pub(crate) channel_editor: Option<ChannelEditor>,
    pub(crate) server_editor: Option<ServerEditor>,
    pub(crate) channel_delete: SettingsAction,
    pub(crate) channel_order: SettingsAction,
    pub(crate) members: MemberUi,
    pub(crate) pokes: Pokes,
    pub modal: Option<Modal>,
    pub voice_menu: Option<VoiceMenu>,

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
    pub device_appearance: Appearance,
    pub theme_filter: ThemeFilter,
    pub theme_editor: Option<ThemeEditor>,
    pub preview_in_app: bool,
    pub appearance_status: Option<Status>,
    pub system_dark: bool,

    pub focus: FocusHandle,
    pub active_field: Option<TextField>,
    /// The field whose whole text is selected (Ctrl+A). Typing or Backspace replaces it.
    pub selected_all: Option<TextField>,
    /// Whether the chat composer has keyboard focus, as of the last key press. It takes text
    /// through its own input handler rather than `active_field`.
    pub composer_focused: bool,
    pub dragging: Option<SliderKind>,
    pub pane_drag: Option<PaneDrag>,
    /// The window's width at the last render, which caps how wide the panes can be.
    pub viewport_width: f32,
    /// Profile pictures by server origin and account (`state::avatars`).
    pub pictures: std::cell::RefCell<crate::state::avatars::Pictures>,
    pub slider_bounds: HashMap<SliderKind, Rc<Cell<Bounds<Pixels>>>>,
    _subscriptions: Vec<Subscription>,

    pub channels: Vec<Channel>,
    pub messages: Vec<Message>,
    pub direct_messages: Vec<Message>,
    pub(crate) direct: crate::state::direct::DirectUi,
    pub chat: crate::state::chat::ChatUi,

    /// Live servers and sessions. `None` in demo mode, where nothing connects.
    pub live: Option<crate::state::Live>,
    /// Text typed into form fields.
    pub form: HashMap<TextField, String>,
    /// Secret fields whose text is shown, toggled by their eye button (`PasswordField`).
    pub revealed: HashSet<TextField>,

    /// The Audio page's saved preferences.
    pub audio: crate::state::audio_prefs::AudioPreferences,
    pub audio_ui: crate::state::audio::AudioUi,
    pub notifications: Notifications,
    /// Shortcuts besides talk, and recording and listening for all of them.
    pub shortcuts: crate::state::shortcuts::Shortcuts,
    pub keys: crate::state::keys::KeysUi,
    /// General, Chat and Screen sharing settings.
    pub prefs: crate::state::prefs::Preferences,
    #[cfg(feature = "screen-share")]
    pub(crate) screen: crate::screen::ScreenUi,
    /// The settings page last opened this run, which the rail's account button returns to.
    pub last_settings: SettingsPage,
    pub identity_ui: crate::state::identity::IdentityUi,
    /// Choices in dropdowns that aren't saved yet, by dropdown ID.
    pub choices: HashMap<SharedString, usize>,
    /// Demo contacts closed from their menu, and those whose blocked state was flipped there.
    pub closed_contacts: HashSet<usize>,
    pub toggled_blocks: HashSet<usize>,
    /// The dropdown whose options are showing.
    pub open_select: Option<&'static str>,
    /// Whether the OS starts Korero.chat at sign-in, and why the last change failed.
    pub autostart: bool,
    pub autostart_error: Option<String>,
    pub update: crate::update::UpdateUi,
    pub call_window: crate::call_window::CallWindowUi,
    /// The main window, which the call window brings back.
    pub main_window: Option<gpui::AnyWindowHandle>,
}

impl KoreroApp {
    pub fn new(demo: bool, appearance: Appearance, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let checks = [
            "chat.avatars",
            "chat.timestamps",
            "chat.group",
            "chat.preview",
            "chat.typing",
            "connect.remember",
            "admin.mentionable",
        ];
        let mut app = Self {
            route: Route::Workspace,
            room_view: RoomView::Chat,
            admin_tab: AdminTab::Overview,
            channel_tab: ChannelTab::Overview,
            channel_editor: None,
            server_editor: None,
            channel_delete: SettingsAction::default(),
            channel_order: SettingsAction::default(),
            members: MemberUi::default(),
            pokes: Pokes::default(),
            modal: None,
            voice_menu: None,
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
            device_appearance: appearance.clone(),
            appearance,
            theme_filter: ThemeFilter::All,
            theme_editor: None,
            preview_in_app: false,
            appearance_status: None,
            system_dark: is_dark_appearance(window.appearance()),
            focus: cx.focus_handle(),
            active_field: None,
            selected_all: None,
            composer_focused: false,
            dragging: None,
            pane_drag: None,
            viewport_width: f32::from(window.viewport_size().width),
            pictures: Default::default(),
            slider_bounds: HashMap::new(),
            // Re-render when the system switches between light and dark, for "Match device".
            _subscriptions: vec![cx.observe_window_appearance(window, |this, window, cx| {
                this.system_dark = is_dark_appearance(window.appearance());
                cx.notify();
            })],
            channels: if demo { data::channels() } else { Vec::new() },
            messages: data::messages(),
            direct_messages: if demo { data::direct_messages() } else { Vec::new() },
            direct: Default::default(),
            chat: Default::default(),
            live: None,
            form: HashMap::from([(TextField::AccountProvider, korero_client::hosted::DEFAULT_PROVIDER.to_owned())]),
            revealed: HashSet::new(),
            audio: Default::default(),
            audio_ui: Default::default(),
            notifications: Notifications::new(window),
            shortcuts: Default::default(),
            keys: Default::default(),
            prefs: Default::default(),
            #[cfg(feature = "screen-share")]
            screen: Default::default(),
            last_settings: SettingsPage::General,
            identity_ui: Default::default(),
            choices: HashMap::new(),
            closed_contacts: HashSet::new(),
            toggled_blocks: HashSet::new(),
            open_select: None,
            // Demo mode never touches the real sign-in entry.
            autostart: !demo && crate::autostart::enabled(),
            autostart_error: None,
            update: Default::default(),
            call_window: Default::default(),
            main_window: Some(window.window_handle()),
        };
        if !demo {
            let live = crate::state::Live::load();
            app.audio = live.profile.audio.clone();
            app.notifications.load_preferences(live.profile.notifications.clone());
            app.shortcuts = live.profile.shortcuts.clone();
            app.prefs = live.profile.preferences.clone();
            crate::i18n::set_language(app.prefs.language);
            if let Some(appearance) = live.hosted.as_ref().and_then(|hosted| hosted.appearance()) {
                window_chrome::apply_preference(window, appearance.native_title_bar, cx);
                app.appearance = appearance;
            }
            if live.identity.is_none() {
                app.modal = Some(Modal::SignIn);
            } else if !live.identity_ready() {
                // The key survived but the profile lost its username: ask for one before connecting.
                app.modal = Some(Modal::LocalIdentity);
                app.active_field = Some(TextField::DisplayName);
                window.focus(&app.focus, cx);
            }
            app.live = Some(live);
            app.open_direct_archive();
            app.load_speech(cx);
            app.check_for_updates_at_launch(cx);
            // Say goodbye to each server on quit so it frees the voice seat immediately instead
            // of waiting for the idle timeout. GPUI gives quit handlers 100ms.
            app._subscriptions.push(cx.on_app_quit(|this, _cx| {
                #[cfg(feature = "screen-share")]
                this.clear_screens(_cx);
                this.close_all_sessions()
            }));
            app._subscriptions.push(cx.observe_window_activation(window, |this, window, cx| {
                #[cfg(feature = "screen-share")]
                {
                    this.update_screen_preview(window.is_window_active());
                    cx.notify();
                }
                if !window.is_window_active() {
                    this.window_deactivated(cx);
                } else {
                    this.sync_hosted_profile(cx);
                }
            }));
            app.restore_saved_servers(cx);
            app.sync_hosted_profile(cx);
        }
        app.refresh_shortcuts(cx);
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
            "pokes" => self.show_demo_pokes(),
            "general" => self.route = settings(SettingsPage::General),
            "appearance" => self.route = settings(SettingsPage::Appearance),
            "theme-editor" => {
                self.route = settings(SettingsPage::Appearance);
                let mut draft = self.appearance.theme_for(self.system_dark).clone();
                draft.name = t_with("settings.appearance.copyName", &[("name", &draft.name)]).chars().take(MAX_NAME_LENGTH).collect();
                self.theme_editor = Some(ThemeEditor::new(&draft, None));
            }
            "chat-settings" => self.route = settings(SettingsPage::Chat),
            "audio" => self.route = settings(SettingsPage::Audio),
            "shortcuts" => self.route = settings(SettingsPage::Shortcuts),
            "account" => self.route = settings(SettingsPage::Account),
            "identity" => self.route = settings(SettingsPage::Account),
            "screen-sharing" => self.route = settings(SettingsPage::ScreenSharing),
            "notifications" => self.route = settings(SettingsPage::Notifications),
            "speech" => self.route = settings(SettingsPage::Speech),
            "update" => self.route = settings(SettingsPage::Update),
            "sign-in" => self.modal = Some(Modal::SignIn),
            "connect" => self.modal = Some(Modal::Connect),
            "create-channel" => self.modal = Some(Modal::CreateChannel),
            "join-password" => self.modal = Some(Modal::JoinPassword(2)),
            "delete-channel" => self.modal = Some(Modal::DeleteChannel(2)),
            "afk" => self.modal = Some(Modal::AfkMessage),
            "talk-request" => self.modal = Some(Modal::TalkRequest),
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
    pub fn update_appearance(&mut self, message: Option<String>, edit: impl Fn(&mut Appearance) + Send + Sync + 'static, cx: &mut Context<Self>) {
        edit(&mut self.appearance);
        self.appearance_status = message.map(Status::Info);
        if self.live.as_ref().is_some_and(|live| live.hosted.is_some()) {
            self.edit_hosted_profile(crate::state::hosted::ProfileEdit::Appearance {
                edit: std::sync::Arc::new(edit),
                fallback: self.device_appearance.clone(),
            }, cx);
        } else {
            self.device_appearance = self.appearance.clone();
            if let Err(error) = self.appearance.save() {
                self.appearance_status = Some(Status::Error(t_with("native.app.couldntSaveAppearanceSettings", &[("error", &error)])));
            }
        }
        cx.notify();
    }

    pub fn apply_account_appearance(&mut self, mut appearance: Appearance, cx: &mut Context<Self>) {
        if self.dragging == Some(SliderKind::GlassIntensity) {
            appearance.glass_intensity = self.appearance.glass_intensity;
        }
        if self.appearance.native_title_bar != appearance.native_title_bar {
            if let Some(window) = cx.windows().into_iter().next() {
                let _ = window.update(cx, |_, window, cx| window_chrome::apply_preference(window, appearance.native_title_bar, cx));
            }
        }
        self.appearance = appearance;
    }

    /// Follows a slider drag. Mouse moves only reach hovered elements, so both the root and
    /// the modal backdrop (which occludes the root) need these.
    pub fn track_slider_drag<E: InteractiveElement>(&self, element: E, cx: &mut Context<Self>) -> E {
        element
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let Some(kind) = this.dragging else { return };
                if event.pressed_button == Some(MouseButton::Left) {
                    this.drag_slider(kind, event.position.x, cx);
                } else {
                    // The button was released outside the window.
                    this.dragging = None;
                    this.finish_slider(kind, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if let Some(kind) = this.dragging.take() {
                    this.finish_slider(kind, cx);
                }
            }))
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
            #[cfg(feature = "screen-share")]
            SliderKind::ScreenVolume => self.set_screen_volume(value as u32),
            SliderKind::PictureZoom => self.set_picture_zoom(value as u32),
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
            SliderKind::MemberVolume => {
                if let Some((account, _)) = self.audio_ui.member_volume.clone() {
                    self.set_member_volume(&account, value as u32, false, cx);
                }
            }
            SliderKind::NotificationVolume => self.set_notification_volume(value as u32),
            SliderKind::SpeechSpeed => self.notifications.preferences.speech.speed = value,
            kind => self.update_audio(false, |audio| match kind {
                SliderKind::InputLevel => audio.input_level = value as u32,
                SliderKind::OutputLevel => audio.output_level = value as u32,
                SliderKind::ActivityThreshold => audio.activity_threshold = value as u32,
                SliderKind::ActivityHold => audio.activity_hold_ms = value as u32,
                SliderKind::GateThreshold => audio.gate_threshold_db = value as i32,
                SliderKind::GateAttenuation => audio.gate_attenuation_db = value as u32,
                SliderKind::GateHold => audio.gate_hold_ms = value as u32,
                _ => {}
            }, cx),
        }
        cx.notify();
    }

    /// A slider's current value and how it reads.
    pub fn slider_value(&self, kind: SliderKind) -> (f32, String) {
        let draft = self.theme_editor.as_ref().map(|editor| &editor.draft);
        let audio = &self.audio;
        let percent = |value: u32| (value as f32, format!("{value}%"));
        match kind {
            #[cfg(feature = "screen-share")]
            SliderKind::ScreenVolume => percent(self.screen_volume()),
            SliderKind::PictureZoom => percent(self.picture_zoom()),
            SliderKind::GlassIntensity => percent(self.appearance.glass_intensity as u32),
            SliderKind::ThemeRadius => {
                let value = draft.map_or(0, |draft| draft.radius);
                (value as f32, format!("{value} px"))
            }
            SliderKind::ThemeTextSize => percent(draft.map_or(100, |draft| draft.text_size) as u32),
            SliderKind::InputLevel => percent(audio.input_level),
            SliderKind::OutputLevel => percent(audio.output_level),
            SliderKind::ActivityThreshold => percent(audio.activity_threshold),
            SliderKind::ActivityHold => (audio.activity_hold_ms as f32, format!("{} ms", audio.activity_hold_ms)),
            SliderKind::GateThreshold => (audio.gate_threshold_db as f32, format!("{} dBFS", audio.gate_threshold_db)),
            SliderKind::GateAttenuation => (audio.gate_attenuation_db as f32, format!("{} dB", audio.gate_attenuation_db)),
            SliderKind::GateHold => (audio.gate_hold_ms as f32, format!("{} ms", audio.gate_hold_ms)),
            SliderKind::MemberVolume => percent(self.audio_ui.member_volume.as_ref().map_or(100, |(account, _)| self.member_volume(account))),
            SliderKind::NotificationVolume => percent(self.notifications.preferences.volume),
            SliderKind::SpeechSpeed => {
                let speed = self.notifications.preferences.speech.speed;
                (speed, format!("{speed:.2}×"))
            }
        }
    }

    /// A slider was released: save what it changed, like the web client's `change` event.
    fn finish_slider(&mut self, kind: SliderKind, cx: &mut Context<Self>) {
        match kind {
            SliderKind::GlassIntensity => {
                let intensity = self.appearance.glass_intensity;
                self.update_appearance(None, move |appearance| appearance.glass_intensity = intensity, cx);
            }
            SliderKind::MemberVolume => {
                if let Some((account, _)) = self.audio_ui.member_volume.clone() {
                    let volume = self.member_volume(&account);
                    self.set_member_volume(&account, volume, true, cx);
                }
            }
            SliderKind::NotificationVolume | SliderKind::SpeechSpeed => self.save_notifications(),
            kind if kind.is_audio() => self.save_audio(),
            _ => {}
        }
    }

    /// The text of a field that takes keyboard input.
    fn field_text_mut(&mut self, field: TextField) -> Option<&mut String> {
        if let TextField::SoundPhrase(sound) = field {
            return Some(&mut self.notifications.preferences.sounds.entry(sound).or_default().phrase);
        }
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
    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.key == "escape" && self.modal == Some(Modal::CropPicture) {
            if !self.live.as_ref().is_some_and(|live| live.account.picture_busy) {
                self.close_modal(cx);
            }
            cx.stop_propagation();
            return;
        }
        #[cfg(feature = "screen-share")]
        if keystroke.key == "escape" {
            if matches!(self.modal, Some(Modal::ScreenShare | Modal::Camera)) {
                self.close_modal(cx);
                cx.stop_propagation();
                return;
            }
            if self.exit_screen_fullscreen(_window, cx) {
                cx.stop_propagation();
                return;
            }
        }
        if keystroke.key == "escape" && matches!(self.modal, Some(Modal::ChatMedia | Modal::DeleteMessage | Modal::DeleteDemoMessage { .. })) {
            if !self.chat.room.as_ref().is_some_and(|room| self.modal == Some(Modal::DeleteMessage) && room.acting) {
                self.close_modal(cx);
            }
            cx.stop_propagation();
            return;
        }
        let Some(field) = self.active_field else { return };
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
                        if field == TextField::ChatSearch {
                            self.queue_chat_search(cx);
                        }
                    }
                }
                _ => {}
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let clipboard = (keystroke.key == "v" && command).then(|| cx.read_from_clipboard()).flatten();
        let pasted = clipboard.and_then(|item| item.text()).map(|text| {
            text.chars().filter(|&c| !c.is_control() || (field.multiline() && c == '\n')).collect::<String>()
        });
        if self.is_selected_all(field) {
            let replaces = keystroke.key == "backspace"
                || (keystroke.key == "enter" && field.multiline())
                || pasted.is_some()
                || (keystroke.key_char.is_some() && !command);
            if replaces {
                self.replace_selection(field);
                if keystroke.key == "backspace" {
                    if field == TextField::ChatSearch {
                        self.queue_chat_search(cx);
                    }
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
            } else if !keystroke.modifiers.modified() {
                self.selected_all = None;
            }
        }
        if field.is_form() {
            let poke_limit = self.poke_max_length();
            let text = self.field_text_mut(field).expect("form field");
            match keystroke.key.as_str() {
                "backspace" => {
                    text.pop();
                }
                "escape" | "tab" => self.active_field = None,
                "enter" if field.multiline() => {
                    if text.chars().count() < field.max_len() {
                        text.push('\n');
                    }
                }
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
                            if field == TextField::PokeMessage {
                                crate::workspace::clamp_poke_draft(text, poke_limit);
                            }
                        }
                        _ => return,
                    }
                }
            }
            if matches!(field, TextField::SoundPhrase(_)) && !matches!(keystroke.key.as_str(), "escape" | "enter" | "tab") {
                self.save_notifications();
            }
            if field == TextField::EmojiSearch {
                self.chat.emoji_scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
            }
            if field == TextField::ChatSearch && !matches!(keystroke.key.as_str(), "escape" | "enter" | "tab") {
                self.queue_chat_search(cx);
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
        if matches!(field, TextField::SoundPhrase(_)) {
            self.save_notifications();
        }
    }

    /// Enter in a form field submits its dialog.
    fn submit_field(&mut self, field: TextField, cx: &mut Context<Self>) {
        match field {
            #[cfg(feature = "screen-share")]
            TextField::ScreenBitrate => self.start_screen_share(cx),
            #[cfg(feature = "screen-share")]
            TextField::CameraBitrate => self.start_camera(cx),
            TextField::ServerAddress => self.connect_submit_address(cx),
            TextField::SetupToken | TextField::ServerPassword | TextField::InvitationCode => self.connect_sign_in(cx),
            TextField::ChannelPassword => {
                if let Some(Modal::JoinPassword(id)) = self.modal {
                    let password = self.field_text(TextField::ChannelPassword);
                    self.join_voice(id, Some(password), cx);
                }
            }
            TextField::AfkMessage => self.save_afk_message(cx),
            TextField::TalkMessage => self.send_talk_request_form(cx),
            TextField::DisplayName => self.submit_local_identity(cx),
            TextField::IdentityPassphrase if self.modal == Some(Modal::LocalIdentity) => self.submit_local_identity(cx),
            TextField::AccountProvider | TextField::AccountUsername | TextField::AccountPassword | TextField::AccountPasswordConfirmation
            | TextField::RecoveryCode | TextField::IdentityPassphrase => self.submit_hosted_account(cx),
            TextField::DeviceLinkPayload | TextField::DeviceLinkCode => self.submit_device_link(cx),
            TextField::ProfileName => self.save_display_name(cx),
            TextField::MemberName | TextField::MemberBadge => self.submit_member_dialog(cx),
            TextField::PokeMessage => self.submit_poke_dialog(None, cx),
            TextField::SoundCue(sound) => self.save_notification_tone(sound, cx),
            TextField::Channel(_) => self.save_channel_settings(cx),
            TextField::Server(field) => self.submit_server_field(field, cx),
            TextField::ExportPassphrase => self.export_identity(cx),
            TextField::ChatSearch => self.load_chat_panel(false, cx),
            TextField::SafetyCode => self.verify_direct_safety(cx),
            _ => {}
        }
    }

    /// A text input bound to a form field: click to type, dots for secrets.
    pub fn form_input(&self, field: TextField, id: impl Into<gpui::ElementId>, placeholder: &str, cx: &Context<Self>) -> Stateful<Div> {
        let value = match field {
            TextField::SoundPhrase(sound) => self.notifications.preferences.sounds.get(&sound).map(|prefs| prefs.phrase.as_str()),
            _ => self.form.get(&field).map(String::as_str),
        }.unwrap_or("");
        let shown = if field.is_secret() && !self.revealed.contains(&field) { "•".repeat(value.chars().count()) } else { value.to_owned() };
        ui::text_input(id, &shown, placeholder, self.active_field == Some(field), self.is_selected_all(field)).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                if this.identity_busy() && matches!(this.modal, Some(Modal::SignIn | Modal::LocalIdentity | Modal::DeviceLinkImport)) {
                    return;
                }
                this.active_field = Some(field);
                this.selected_all = None;
                window.focus(&this.focus, cx);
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
    pub fn check(&self, key: &'static str, label: impl Into<SharedString>, cx: &mut Context<Self>) -> crate::components::Checkbox {
        crate::components::Checkbox::new(ElementId::Name(key.into()), label, self.checks.contains(key)).on_toggle(cx.listener(move |this, checked: &bool, _, cx| {
            if *checked {
                this.checks.insert(key);
            } else {
                this.checks.remove(key);
            }
            cx.notify();
        }))
    }

    pub fn open_modal(&mut self, modal: Modal, cx: &mut Context<Self>) {
        if modal != Modal::CropPicture && self.modal == Some(Modal::CropPicture) {
            self.discard_picture_crop(cx);
        }
        if modal != Modal::MemberAction && self.modal == Some(Modal::MemberAction) {
            self.clear_member_dialog();
        }
        if modal != Modal::Poke && self.modal == Some(Modal::Poke) {
            self.clear_poke_dialog();
        }
        #[cfg(feature = "screen-share")]
        if modal != Modal::ScreenShare && self.modal == Some(Modal::ScreenShare) {
            self.close_screen_setup();
        }
        #[cfg(feature = "screen-share")]
        if modal != Modal::Camera && self.modal == Some(Modal::Camera) {
            self.close_camera_setup();
        }
        if modal != Modal::ChatMedia && self.modal == Some(Modal::ChatMedia) {
            self.close_chat_viewer(cx);
        }
        self.modal = Some(modal);
        cx.notify();
    }

    pub fn close_modal(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "screen-share")]
        if self.modal == Some(Modal::ScreenShare) && self.close_screen_picker(cx) {
            return;
        }
        if self.modal == Some(Modal::RevokeSession) {
            if let Some(live) = self.live.as_mut() {
                live.account.revoke = None;
            }
        }
        match self.modal.take() {
            #[cfg(feature = "screen-share")]
            Some(Modal::ScreenShare) => self.close_screen_setup(),
            #[cfg(feature = "screen-share")]
            Some(Modal::Camera) => self.close_camera_setup(),
            Some(Modal::CropPicture) => self.discard_picture_crop(cx),
            Some(Modal::CreateChannel) => self.clear_channel_editor(),
            Some(Modal::DeleteChannel(_)) => self.channel_delete = SettingsAction::default(),
            Some(Modal::MemberAction) => self.clear_member_dialog(),
            Some(Modal::Poke) => self.clear_poke_dialog(),
            Some(Modal::ChatMedia) => self.close_chat_viewer(cx),
            Some(Modal::DeleteMessage) => {
                if let Some(room) = &mut self.chat.room {
                    room.delete = None;
                }
            }
            Some(Modal::DeleteDirect) => self.direct.deleting = None,
            Some(Modal::RecoveryCode | Modal::DeviceLinkExport | Modal::DeviceLinkImport) => self.reset_identity_form(),
            Some(Modal::SignOut) => self.identity_ui.sign_out_error = None,
            Some(Modal::SafetyCode) => {
                self.direct.safety_route = None;
                self.form.remove(&TextField::SafetyCode);
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn go(&mut self, route: Route, cx: &mut Context<Self>) {
        if route != Route::Settings(SettingsPage::Account) && self.modal == Some(Modal::CropPicture) {
            self.close_modal(cx);
        }
        // Leaving the Audio page stops the microphone preview, as the web page does on unmount.
        if route != Route::Settings(SettingsPage::Audio) {
            self.stop_preview(cx);
        }
        self.keys.capturing = None;
        if let Route::Settings(page) = route {
            self.last_settings = page;
        }
        self.route = route;
        self.sync_chat(cx);
        cx.notify();
    }

    pub fn show_room(&mut self, view: RoomView, cx: &mut Context<Self>) {
        if self.room_view != view {
            if self.room_view == RoomView::LiveContact {
                self.close_emoji_picker(cx);
                self.chat.compose.timestamp = None;
            }
            if matches!(self.room_view, RoomView::ChannelSettings(_)) {
                self.clear_channel_editor();
            }
            if self.room_view == RoomView::ServerSettings {
                self.clear_server_editor();
            }
        }
        self.route = Route::Workspace;
        self.room_view = view;
        self.sync_chat(cx);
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

impl KoreroApp {
    /// The server rail's and channel pane's widths, fitted to the window.
    pub fn pane_widths(&self) -> (f32, f32) {
        crate::state::prefs::pane_widths(self.prefs.rail_width, self.prefs.channel_width, self.viewport_width)
    }

    pub fn rail_width(&self) -> f32 {
        self.pane_widths().0
    }

    pub fn channel_width(&self) -> f32 {
        self.pane_widths().1
    }

    /// `PaneDivider.svelte`: the bar to the right of `pane`. Dragging it resizes the pane within
    /// its limits, and a double click restores the default width.
    fn pane_divider(&self, pane: Pane, cx: &mut Context<Self>) -> impl IntoElement {
        let id = match pane {
            Pane::Rail => "rail-divider",
            Pane::Channel => "channel-divider",
        };
        let active = self.pane_drag.is_some_and(|drag| drag.pane == pane);
        crate::components::pane_divider()
            .id(id)
            .when(active, |this| this.bg(foreground()))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if event.click_count >= 2 {
                    this.pane_drag = None;
                    let (rail, channel) = (crate::state::prefs::RAIL_WIDTH, crate::state::prefs::CHANNEL_WIDTH);
                    this.update_prefs(|prefs| match pane {
                        Pane::Rail => prefs.rail_width = rail,
                        Pane::Channel => prefs.channel_width = channel,
                    }, cx);
                    return;
                }
                let start_width = match pane {
                    Pane::Rail => this.rail_width(),
                    Pane::Channel => this.channel_width(),
                };
                this.pane_drag = Some(PaneDrag { pane, start_x: event.position.x, start_width });
                cx.notify();
            }))
    }

    /// Follows a divider drag from the root, since the pointer soon leaves the 6px bar.
    fn track_pane_drag(&self, element: Div, cx: &mut Context<Self>) -> Div {
        element
            .when(self.pane_drag.is_some(), |this| this.cursor(CursorStyle::ResizeLeftRight))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let Some(drag) = this.pane_drag else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    // The button was released outside the window.
                    this.finish_pane_drag(cx);
                    return;
                }
                let width = drag.start_width + f32::from(event.position.x - drag.start_x);
                // Store the width as fitted, so dragging back from past a limit responds at once.
                let (rail, channel) = this.pane_widths();
                let (rail, channel) = match drag.pane {
                    Pane::Rail => (width, channel),
                    Pane::Channel => (rail, width),
                };
                let (rail, channel) = crate::state::prefs::pane_widths(rail, channel, this.viewport_width);
                match drag.pane {
                    Pane::Rail => this.prefs.rail_width = rail,
                    Pane::Channel => this.prefs.channel_width = channel,
                }
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.finish_pane_drag(cx)))
    }

    /// Saves the width a drag ended at.
    fn finish_pane_drag(&mut self, cx: &mut Context<Self>) {
        if self.pane_drag.take().is_some() {
            self.update_prefs(|_| {}, cx);
        }
    }
}

impl Render for KoreroApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::apply(self.shown_theme(), self.appearance.glass());
        self.viewport_width = f32::from(window.viewport_size().width);
        #[cfg(feature = "screen-share")]
        self.update_screen_preview(window.is_window_active());

        let custom_title_bar = window_chrome::uses_custom_title_bar(window);
        let show_title_bar = custom_title_bar && !window.is_fullscreen();
        let contact_open = matches!(self.room_view, RoomView::Contact(_) | RoomView::LiveContact)
            && self.route == Route::Workspace;

        let shell = div()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(self.render_rail(cx))
            .child(self.pane_divider(Pane::Rail, cx));

        let shell = match self.route {
            Route::Workspace if contact_open => shell.child(self.render_room(window, cx)),
            Route::Workspace => shell
                .child(self.render_channel_pane(cx))
                .child(self.pane_divider(Pane::Channel, cx))
                .child(self.render_room(window, cx)),
            Route::Settings(page) => shell.child(self.render_settings(page, custom_title_bar, cx)),
        };

        let root = div()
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
            // Shortcuts come first, before text fields see the key.
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.composer_focused = this.message_editor().is_some_and(|editor| editor.read(cx).is_focused(window));
                if this.shortcut_key_down(event, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(Self::on_key_down))
            .capture_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, cx| this.shortcut_key_up(event, cx)))
            .on_modifiers_changed(cx.listener(|this, event: &gpui::ModifiersChangedEvent, _, cx| this.shortcut_modifiers_changed(event, cx)))
            .capture_any_mouse_down(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| this.shortcut_mouse(event.button, true, cx)))
            .capture_any_mouse_up(cx.listener(|this, event: &gpui::MouseUpEvent, _, cx| this.shortcut_mouse(event.button, false, cx)))
            // Clicking anywhere ends text editing and closes dropdowns; their own click handlers
            // start them again.
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                let editing = this.active_field.take().is_some();
                let selecting = this.open_select.take().is_some();
                if editing || selecting {
                    cx.notify();
                }
            }));
        let root = self.track_pane_drag(root, cx);
        let root = self.track_slider_drag(root, cx)
            .when(theme::glass_enabled(), |this| this.child(glass_backdrop()));
        #[cfg(debug_assertions)]
        let root = root.child(window_chrome::development_banner());
        let root = root
            .when(show_title_bar, |this| this.child(window_chrome::title_bar(window, cx)))
            .child(shell);
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        let root = root.when(show_title_bar && window.is_resizable() && !window.is_maximized(), |this| {
            this.children(window_chrome::resize_handles())
        });
        let root = root.children(self.poke_overlays(cx));
        #[cfg(feature = "screen-share")]
        let root = root.children(self.floating_screen_viewer(window, cx)).children(self.screen_fullscreen(window, cx));
        root.when_some(self.modal, |this, modal| this.child(self.render_modal(modal, cx)))
            .when_some(self.chat_lightbox(), |this, lightbox| this.child(lightbox))
    }
}
