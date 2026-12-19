//! Device preferences from the General, Chat and Screen sharing settings pages. Saved in
//! `profile.json` with the rest of the profile.

use crate::i18n::t;
use serde::{Deserialize, Serialize};

/// A setting chosen from a dropdown: its options in order and their labels.
pub trait Choice: Copy + PartialEq + 'static {
    const ALL: &'static [Self];
    fn label(self) -> &'static str;

    fn index(self) -> usize {
        Self::ALL.iter().position(|item| *item == self).unwrap_or(0)
    }
}

macro_rules! choice {
    ($name:ident { $($variant:ident => $label:expr),* $(,)? } default $default:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub enum $name {
            $($variant,)*
        }
        impl Choice for $name {
            const ALL: &'static [Self] = &[$(Self::$variant),*];
            fn label(self) -> &'static str {
                match self { $(Self::$variant => $label),* }
            }
        }
        impl Default for $name {
            fn default() -> Self {
                Self::$default
            }
        }
    };
}

choice!(Language { System => t("native.state.prefs.systemDefault"), English => t("native.state.prefs.english") } default System);
choice!(Clock { System => t("native.state.prefs.systemDefault"), Twelve => t("native.state.prefs.n12Hour230Pm"), TwentyFour => t("native.state.prefs.n24Hour1430") } default System);
choice!(Fullscreen { Screen => t("native.state.prefs.wholeScreen"), Window => t("native.state.prefs.appWindow") } default Screen);
choice!(Density { Comfortable => t("native.state.prefs.comfortable"), Compact => t("native.state.prefs.compact") } default Comfortable);
choice!(Codec { Auto => t("native.state.prefs.automatic"), H264 => t("native.state.prefs.h264"), Vp8 => "VP8" } default Auto);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    pub language: Language,
    pub clock: Clock,
    pub fullscreen: Fullscreen,
    pub density: Density,
    pub screen_codec: Codec,
    pub hide_preview_in_background: bool,
    pub screen_capture: ScreenCapture,
    pub camera_capture: CameraCapture,
    /// The emoji picker's "recently used" row, newest first (`recent-emoji.ts`).
    pub recent_emoji: Vec<String>,
    /// The dragged widths of the server rail and channel pane, as wanted before fitting them to
    /// the window (`PaneDivider.svelte`).
    pub rail_width: f32,
    pub channel_width: f32,
    /// Look for a newer release once each launch.
    pub check_updates: bool,
}

/// Default, smallest and largest pane widths, as in the web client's `+layout.svelte`.
pub const RAIL_WIDTH: f32 = 230.;
pub const RAIL_MIN: f32 = 180.;
pub const RAIL_MAX: f32 = 340.;
pub const CHANNEL_WIDTH: f32 = 366.;
pub const CHANNEL_MIN: f32 = 222.;
pub const CHANNEL_MAX: f32 = 500.;

/// The rail and channel pane widths that fit a window `viewport` pixels wide, keeping room for
/// the chat: the rail leaves at least 530 pixels, the channel pane at least 298 beside both.
pub fn pane_widths(rail: f32, channel: f32, viewport: f32) -> (f32, f32) {
    let rail = rail.clamp(RAIL_MIN, RAIL_MIN.max(RAIL_MAX.min(viewport - 530.)));
    let channel = channel.clamp(CHANNEL_MIN, CHANNEL_MIN.max(CHANNEL_MAX.min(viewport - rail - 298.)));
    (rail.round(), channel.round())
}

/// How many recently used emoji the picker keeps.
pub const RECENT_EMOJI_LIMIT: usize = 8;

impl Preferences {
    /// Moves `emoji` to the front of the recently used list.
    pub fn push_recent_emoji(&mut self, emoji: &str) {
        self.recent_emoji.retain(|entry| entry != emoji);
        self.recent_emoji.insert(0, emoji.to_owned());
        self.recent_emoji.truncate(RECENT_EMOJI_LIMIT);
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: Language::default(),
            clock: Clock::default(),
            fullscreen: Fullscreen::default(),
            density: Density::default(),
            screen_codec: Codec::default(),
            hide_preview_in_background: true,
            screen_capture: ScreenCapture::default(),
            camera_capture: CameraCapture::default(),
            recent_emoji: Vec::new(),
            rail_width: RAIL_WIDTH,
            channel_width: CHANNEL_WIDTH,
            check_updates: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScreenCapture {
    pub height: Option<u32>,
    pub fps: u32,
    pub video_kbps: u32,
    pub system_audio: bool,
    pub audio_kbps: u32,
    pub audio_volume: u32,
}

impl Default for ScreenCapture {
    fn default() -> Self {
        Self { height: Some(1080), fps: 30, video_kbps: 6000, system_audio: false, audio_kbps: 128, audio_volume: 100 }
    }
}

/// The camera dialog's choices (`defaultCameraCapture` in the web client).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CameraCapture {
    pub height: u32,
    pub fps: u32,
    pub video_kbps: u32,
    /// The camera last used, by `korero_screen::Camera::id`.
    pub device: Option<String>,
}

impl Default for CameraCapture {
    fn default() -> Self {
        Self { height: 720, fps: 30, video_kbps: 2000, device: None }
    }
}

impl Clock {
    /// Whether times use the 24-hour clock. "System default" follows the locale: only US,
    /// Canadian, Australian, New Zealand, Indian and Philippine English use 12 hours.
    pub fn twenty_four(self) -> bool {
        match self {
            Clock::Twelve => false,
            Clock::TwentyFour => true,
            Clock::System => {
                let locale = ["LC_ALL", "LC_TIME", "LANG"].iter().find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty())).unwrap_or_default();
                let twelve = ["en_US", "en_CA", "en_AU", "en_NZ", "en_IN", "en_PH"].iter().any(|prefix| locale.starts_with(prefix));
                !twelve && !locale.is_empty() && locale != "C" && locale != "POSIX"
            }
        }
    }

    /// Reformats a `9:02 AM` style time for this clock.
    pub fn format(self, time: &str) -> String {
        if !self.twenty_four() {
            return time.to_owned();
        }
        let Some((clock, period)) = time.split_once(' ') else { return time.to_owned() };
        let Some((hour, minute)) = clock.split_once(':') else { return time.to_owned() };
        let Ok(hour) = hour.parse::<u32>() else { return time.to_owned() };
        let hour = match (period, hour) {
            ("AM", 12) => 0,
            ("PM", 12) => 12,
            ("PM", hour) => hour + 12,
            (_, hour) => hour,
        };
        format!("{hour:02}:{minute}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_twenty_four_hour_times() {
        assert_eq!(Clock::TwentyFour.format("9:02 AM"), "09:02");
        assert_eq!(Clock::TwentyFour.format("12:30 AM"), "00:30");
        assert_eq!(Clock::TwentyFour.format("2:30 PM"), "14:30");
        assert_eq!(Clock::Twelve.format("2:30 PM"), "2:30 PM");
    }

    #[test]
    fn pane_widths_fit_the_window() {
        assert_eq!(pane_widths(RAIL_WIDTH, CHANNEL_WIDTH, 1440.), (230., 366.));
        assert_eq!(pane_widths(1000., 1000., 1440.), (340., 500.));
        assert_eq!(pane_widths(0., 0., 1440.), (180., 222.));
        // A narrow window shrinks both panes, but never below their minimums.
        assert_eq!(pane_widths(300., 400., 900.), (300., 302.));
        assert_eq!(pane_widths(300., 400., 600.), (180., 222.));
        let prefs: Preferences = serde_json::from_str("{}").unwrap();
        assert_eq!((prefs.rail_width, prefs.channel_width), (RAIL_WIDTH, CHANNEL_WIDTH));
    }

    #[test]
    fn choices_round_trip() {
        assert_eq!(Clock::ALL[Clock::TwentyFour.index()], Clock::TwentyFour);
        let prefs: Preferences = serde_json::from_str(r#"{"clock":"twentyFour"}"#).unwrap();
        assert_eq!(prefs.clock, Clock::TwentyFour);
        assert_eq!(prefs.fullscreen, Fullscreen::Screen);
        assert_eq!(prefs.screen_codec, Codec::Auto);
        let prefs: Preferences = serde_json::from_str(r#"{"screenCodec":"h264"}"#).unwrap();
        assert_eq!(prefs.screen_codec, Codec::H264);
    }
}
