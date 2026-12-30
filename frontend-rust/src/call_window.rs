//! The pop-out call window, the desktop counterpart of `CallPictureInPicture.svelte`: a small
//! window that stays above other apps with the call roster and mute, deafen and leave controls.
//! It follows the server you're in voice on, even when another one is focused.

use crate::i18n::{t, t_with};
use gpui::{
    div, prelude::*, px, size, AnyElement, AnyWindowHandle, Bounds, Context, FontWeight, SharedString, Subscription, WeakEntity,
    Window, WindowBounds, WindowDecorations, WindowKind, WindowOptions,
};
use korero_client::{PresenceUpdate, Snapshot};

use crate::app::KoreroApp;
use crate::components::Tooltip;
use crate::theme::{self, *};
use crate::ui::{self, Size, Variant};

#[derive(Default)]
pub struct CallWindowUi {
    serial: usize,
    open: Option<(usize, Option<AnyWindowHandle>)>,
}

impl CallWindowUi {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

/// What the window shows, read from the voice server's snapshot (or the demo data).
struct Call<'a> {
    /// The live server's index; `None` in demo mode.
    server: Option<usize>,
    channel: SharedString,
    muted: bool,
    deafened: bool,
    participants: Vec<CallParticipant<'a>>,
}

struct CallParticipant<'a> {
    name: &'a str,
    account_id: Option<&'a str>,
    own: bool,
    speaking: bool,
}

impl<'a> Call<'a> {
    fn from_snapshot(server: usize, snapshot: &'a Snapshot, transmitting: bool) -> Option<Self> {
        let channel_id = snapshot.channel_id.as_deref()?;
        let me = snapshot.me();
        let own = CallParticipant {
            name: me.map_or(snapshot.account.display_name.as_str(), |member| member.display_name.as_str()),
            account_id: Some(&snapshot.account.id),
            own: true,
            speaking: transmitting,
        };
        // The channel tree can carry activity from before this client joined.
        let tree = snapshot.channel_members.as_ref().and_then(|all| all.get(channel_id));
        let peers = snapshot.members.iter()
            .filter(|member| member.connection_id != snapshot.connection_id)
            .map(|member| CallParticipant {
                name: &member.display_name,
                account_id: Some(&member.account_id),
                own: false,
                speaking: member.speaking || tree.is_some_and(|members| {
                    members.iter().any(|entry| entry.connection_id == member.connection_id && entry.speaking)
                }),
            });
        Some(Self {
            server: Some(server),
            channel: snapshot.channel(channel_id).map_or_else(|| t("call.pip.voice").into(), |channel| channel.name.clone().into()),
            muted: me.is_some_and(|me| me.muted || me.admin_muted || me.can_talk == Some(false)),
            deafened: me.is_some_and(|me| me.deafened || me.admin_deafened),
            participants: std::iter::once(own).chain(peers).collect(),
        })
    }
}

struct CallWindow {
    app: WeakEntity<KoreroApp>,
    _subscriptions: Vec<Subscription>,
}

impl CallWindow {
    fn new(app: WeakEntity<KoreroApp>, id: usize, parent: AnyWindowHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::window_chrome::keep_above(window);
        let handle = window.window_handle();
        let mut subscriptions = vec![
            // Closing the main window closes this one too.
            cx.on_window_closed(move |cx, closed| {
                if closed == parent.window_id() {
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, _| window.remove_window());
                    });
                }
            }),
            cx.on_release(move |call, cx| {
                let _ = call.app.update(cx, |app, cx| {
                    if app.call_window.open.as_ref().is_some_and(|(open, _)| *open == id) {
                        app.call_window.open = None;
                        cx.notify();
                    }
                });
            }),
        ];
        if let Some(app) = app.upgrade() {
            subscriptions.push(cx.observe(&app, |_, _, cx| cx.notify()));
        }
        Self { app, _subscriptions: subscriptions }
    }
}

impl Render for CallWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.app.update(cx, |app, cx| {
            theme::apply(app.shown_theme(), app.appearance.glass());
            app.call_window_content(window, cx)
        }).ok();
        div()
            .size_full()
            .flex()
            .flex_col()
            .font_family(FONT_FAMILY)
            .text_size(text_body())
            .line_height(line_height())
            .bg(background())
            .text_color(foreground())
            .children(content)
    }
}

impl KoreroApp {
    fn call(&self) -> Option<Call<'_>> {
        let Some(live) = &self.live else {
            let channel = self.channels.get(self.voice_channel?)?;
            let name = "Ward";
            let own = CallParticipant {
                name,
                account_id: None,
                own: true,
                speaking: channel.members.iter().any(|member| member.name.as_ref() == name && member.speaking),
            };
            let peers = channel.members.iter()
                .filter(|member| member.name.as_ref() != name)
                .map(|member| CallParticipant {
                    name: &member.name,
                    account_id: None,
                    own: false,
                    speaking: member.speaking,
                });
            return Some(Call {
                server: None,
                channel: channel.name.clone(),
                muted: self.muted,
                deafened: self.deafened,
                participants: std::iter::once(own).chain(peers).collect(),
            });
        };
        let index = self.voice_server()?;
        let server = live.servers.get(index)?;
        let snapshot = server.snapshot()?;
        let transmitting = server.voice_status.as_ref().is_some_and(|status| status.transmitting);
        Call::from_snapshot(index, snapshot, transmitting)
    }

    /// Opens the call window, or brings it forward if it's open.
    pub fn pop_out_call(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some((_, Some(handle))) = self.call_window.open {
            let _ = handle.update(cx, |_, window, _| window.activate_window());
            return;
        }
        if self.call_window.open.is_some() || self.call().is_none() {
            return;
        }
        self.call_window.serial += 1;
        let id = self.call_window.serial;
        self.call_window.open = Some((id, None));
        let parent = window.window_handle();
        let app = cx.weak_entity();
        let display = window.display(cx);
        let size = size(px(280.), px(196.));
        // Bottom right of the main window's display, clear of the edge.
        let bounds = display.as_ref().map_or_else(
            || Bounds::centered(None, size, cx),
            |display| {
                let area = display.bounds();
                Bounds::new(area.bottom_right() - gpui::point(size.width + px(24.), size.height + px(64.)), size)
            },
        );
        let options = WindowOptions {
            titlebar: Some(gpui::TitlebarOptions { title: Some(t("native.callWindow.koreroChatCall").into()), ..Default::default() }),
            window_decorations: Some(WindowDecorations::Server),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(gpui::size(px(220.), px(160.))),
            display_id: display.map(|display| display.id()),
            // macOS keeps pop-ups above other apps; elsewhere `keep_above` asks the system.
            kind: if cfg!(target_os = "macos") { WindowKind::PopUp } else { WindowKind::Normal },
            focus: false,
            app_id: Some("chat.korero.gpui".into()),
            ..Default::default()
        };
        let open = cx.open_window(options, move |window, cx| cx.new(|cx| CallWindow::new(app, id, parent, window, cx)));
        cx.spawn(async move |this, cx| {
            let result = open.await;
            let handle = result.as_ref().ok().copied().map(AnyWindowHandle::from);
            let kept = this.update(cx, |app, cx| {
                let Some(open) = app.call_window.open.as_mut().filter(|(open, _)| *open == id) else { return false };
                match result {
                    Ok(_) => open.1 = handle,
                    Err(error) => {
                        app.call_window.open = None;
                        if let Some(live) = app.live.as_mut() {
                            live.notice = Some(t_with("native.callWindow.couldntOpenCallWindow", &[("error", &error)]));
                        }
                    }
                }
                cx.notify();
                true
            }).unwrap_or(false);
            if !kept {
                if let Some(handle) = handle {
                    cx.update(|cx| { let _ = handle.update(cx, |_, window, _| window.remove_window()); });
                }
            }
        }).detach();
        cx.notify();
    }

    pub fn close_call_window(&mut self, cx: &mut Context<Self>) {
        let Some((_, handle)) = self.call_window.open.take() else { return };
        if let Some(handle) = handle {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            });
        }
        cx.notify();
    }

    /// Closes the call window once the call is over.
    pub fn sync_call_window(&mut self, cx: &mut Context<Self>) {
        if self.call_window.is_open() && self.call().is_none() {
            self.close_call_window(cx);
        }
    }

    fn call_presence(&mut self, server: Option<usize>, update: PresenceUpdate, cx: &mut Context<Self>) {
        match server {
            Some(index) => self.send_presence_on(index, update, cx),
            None => self.send_presence(update, cx),
        }
    }

    fn call_window_content(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(call) = self.call() else {
            return div().p(space::LG).child(ui::hint_text(t("native.callWindow.youLeftVoiceChannel"))).into_any_element();
        };
        let server = call.server;
        let avatar_server = server.unwrap_or(self.focused_server);
        let (muted, deafened) = (call.muted, call.deafened);
        let control = |id: &'static str, icon: &'static str, label: &'static str, active: bool| {
            ui::button(id, Variant::Outline, Size::Icon)
                .tooltip(Tooltip::text(label))
                .when(active, |button| button.border_color(theme::mix(destructive(), 0.55, border())).bg(theme::mix(destructive(), 0.18, background())))
                .child(ui::icon(icon, 16., if active { destructive() } else { foreground() }))
        };

        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::SM)
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(call.channel.clone()))
            .when(deafened, |row| row.child(ui::icon("headphone-off", 14., muted_foreground())))
            .when(muted && !deafened, |row| row.child(ui::icon("mic-off", 14., muted_foreground())));

        let roster = div()
            .w_full()
            .min_h(gpui::relative(1.))
            .flex()
            .flex_wrap()
            .content_center()
            .justify_center()
            .gap(space::MD)
            .children(call.participants.iter().map(|participant| {
                let avatar = self.account_avatar_on(avatar_server, participant.name, participant.account_id, 36., cx)
                    .speaking(participant.speaking);
                let label = if participant.own { t("common.you") } else { participant.name };
                div()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .items_center()
                    .w(px(56.))
                    .gap(space::XXS)
                    .child(avatar)
                    .child(div().w_full().truncate().text_center().text_size(text_caption()).line_height(gpui::relative(1.)).child(SharedString::from(label)))
            }));
        let body = div().id("call-participants").flex_1().min_h_0().overflow_y_scroll().child(roster);

        let controls = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(space::SM)
            .child(control("call-mute", if muted { "mic-off" } else { "mic" }, if muted { t("native.callWindow.unmute") } else { t("native.callWindow.mute") }, muted)
                .on_click(cx.listener(move |app, _, _, cx| app.call_presence(server, PresenceUpdate { muted: Some(!muted), ..Default::default() }, cx))))
            .child(control("call-deafen", if deafened { "headphone-off" } else { "headphones" }, if deafened { t("voice.undeafen") } else { t("voice.deafen") }, deafened)
                .on_click(cx.listener(move |app, _, _, cx| app.call_presence(server, PresenceUpdate { deafened: Some(!deafened), ..Default::default() }, cx))))
            .child(control("call-show", "app-window", t("native.callWindow.showKoreroChat"), false)
                .on_click(cx.listener(move |app, _, _, cx| app.show_main_window(server, cx))))
            .child(ui::button("call-leave", Variant::Destructive, Size::Icon)
                .tooltip(Tooltip::text(t("voice.leave")))
                .child(ui::icon("phone-off", 16., Variant::Destructive.foreground()))
                .on_click(cx.listener(move |app, _, _, cx| match server {
                    Some(index) => app.leave_voice_on(index, cx),
                    None => app.leave_voice(cx),
                })));

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(space::MD)
            .p(space::LG)
            .child(header)
            .child(body)
            .child(controls)
            .into_any_element()
    }

    /// Brings the main window forward, showing the voice server.
    fn show_main_window(&mut self, server: Option<usize>, cx: &mut Context<Self>) {
        if let Some(index) = server.filter(|&index| index != self.focused_server) {
            self.focus_server(index, cx);
        }
        if let Some(handle) = self.main_window {
            let _ = handle.update(cx, |_, window, _| window.activate_window());
        }
    }
}
