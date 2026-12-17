//! The main workspace: server rail, channel pane and room pane (`routes/+page.svelte`).

mod admin;
mod artwork;
mod channel_settings;
mod channels;
mod chat;
mod rail;
mod server_settings;
mod settings_support;

pub(crate) use channel_settings::{ChannelEditor, ChannelField};
pub(crate) use server_settings::{ServerEditor, ServerField};
pub(crate) use settings_support::SettingsAction;
