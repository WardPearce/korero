use gpui::{
    div, prelude::*, px, relative, AnyElement, Context, Div, ElementId, Entity, FontWeight, SharedString, Window,
};
use korero_client::ScreenShare;
use korero_screen::{ShareStatus, SourceKind};

use crate::{
    app::{KoreroApp, RoomView, Route, SliderKind, TextField},
    components::{Button, Checkbox, ContextMenu, DialogActions, Field, Hint, IconButton, Menu, MenuItem, Select, VolumeSlider},
    theme::*,
    ui,
};

use super::{video::Video, Tile};

const HEIGHTS: [Option<u32>; 6] = [None, Some(360), Some(480), Some(720), Some(1080), Some(1440)];
const FPS: [u32; 4] = [5, 15, 30, 60];
const AUDIO_BITRATES: [u32; 6] = [64, 96, 128, 192, 256, 320];

fn selected<T: PartialEq>(values: &[T], value: &T) -> Option<usize> {
    values.iter().position(|entry| entry == value)
}

impl KoreroApp {
    pub(crate) fn screen_share_button(&self, cx: &mut Context<Self>) -> Button {
        let blocker = self.live.as_ref().and(self.screen_share_blocker());
        Button::new("share-screen")
            .icon("monitor-up")
            .label(if self.screen.publishing.is_empty() {
                "Screenshare"
            } else {
                "Share another screen"
            })
            .tooltip(blocker.unwrap_or("Share screen"))
            .disabled(blocker.is_some())
            .on_click(cx.listener(|this, _, _, cx| this.open_screen_setup(cx)))
    }

    pub(crate) fn screen_share_setup(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(draft) = &self.screen.draft else {
            return div().into_any_element();
        };
        let settings = draft.settings;
        let opening = draft.opening.is_some();
        let preview = draft.preview.as_ref().map(|preview| preview.video.clone());
        let preview_label = draft.preview.as_ref().map(|preview| preview.source.clone());
        let application_audio = cfg!(any(target_os = "windows", target_os = "macos"))
            && draft.preview.as_ref().is_some_and(|preview| preview.kind == SourceKind::Window);
        let audio_label = if application_audio {
            "Share application audio"
        } else {
            "Share system audio"
        };
        let error = draft.error.clone();
        let choose_source = Button::new("choose-screen-source")
            .icon("monitor")
            .label(if opening {
                "Opening source picker…"
            } else if preview.is_some() {
                "Change source"
            } else {
                "Choose source"
            })
            .disabled(opening)
            .on_click(cx.listener(|this, _, window, cx| this.choose_screen_source(window, cx)));
        let resolution = Select::new(
            "screen-resolution",
            HEIGHTS.map(|height| height.map_or("Source".into(), |height| format!("{height}p"))),
        )
        .selected(selected(&HEIGHTS, &settings.height))
        .on_select(cx.listener(|this, index: &usize, _, cx| {
            if let Some(draft) = &mut this.screen.draft {
                draft.settings.height = HEIGHTS[*index];
            }
            cx.notify();
        }));
        let fps = Select::new("screen-fps", FPS.map(|fps| format!("{fps} FPS")))
            .selected(selected(&FPS, &settings.fps))
            .on_select(cx.listener(|this, index: &usize, _, cx| {
                if let Some(draft) = &mut this.screen.draft {
                    draft.settings.fps = FPS[*index];
                }
                cx.notify();
            }));
        let audio = Select::new("screen-audio-bitrate", AUDIO_BITRATES.map(|kbps| kbps.to_string()))
            .selected(selected(&AUDIO_BITRATES, &settings.audio_kbps))
            .on_select(cx.listener(|this, index: &usize, _, cx| {
                if let Some(draft) = &mut this.screen.draft {
                    draft.settings.audio_kbps = AUDIO_BITRATES[*index];
                }
                cx.notify();
            }));
        let ready = preview.is_some() && !opening && self.may_share_screen();
        div()
            .flex()
            .flex_col()
            .gap(space::LG)
            .when_some(preview, |body, video| {
                body.child(stage(video).aspect_ratio(16. / 9.).max_h(px(250.)))
            })
            .when_some(preview_label, |body, label| body.child(Hint::new(label)))
            .child(choose_source)
            .child(
                div()
                    .flex()
                    .gap(space::MD)
                    .child(div().flex_1().min_w_0().child(Field::new("Resolution", resolution)))
                    .child(div().flex_1().min_w_0().child(Field::new("Frame rate", fps)))
                    .child(div().flex_1().min_w_0().child(Field::new(
                        "Video bitrate (kbps)",
                        self.form_input(TextField::ScreenBitrate, "screen-bitrate", "6000", cx),
                    ))),
            )
            .child(
                Checkbox::new("screen-system-audio", audio_label, settings.system_audio).on_toggle(cx.listener(
                    |this, checked: &bool, _, cx| {
                        if let Some(draft) = &mut this.screen.draft {
                            draft.settings.system_audio = *checked;
                        }
                        cx.notify();
                    },
                )),
            )
            .when(settings.system_audio, |body| {
                body.child(Field::new("Audio bitrate (kbps)", audio))
                    .child(self.slider_control(SliderKind::ScreenVolume, "Volume viewers hear", cx))
                    .child(Hint::new(if cfg!(target_os = "linux") {
                        "Shares the default output, including any Korero playback."
                    } else if application_audio {
                        "Shares audio from the selected window’s application."
                    } else {
                        "Shares everything playing on this device except Korero’s own sounds."
                    }))
            })
            .when_some(error, |body, error| body.child(ui::form_error(error)))
            .child(
                DialogActions::new()
                    .child(
                        Button::new("cancel-screen")
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    )
                    .child(
                        Button::new("start-screen")
                            .primary()
                            .label("Start sharing")
                            .disabled(!ready)
                            .on_click(cx.listener(|this, _, _, cx| this.start_screen_share(cx))),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn screen_source_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(draft) = &self.screen.draft else {
            return div().into_any_element();
        };
        let sections = [
            ("Screens", SourceKind::Display, "monitor"),
            ("Windows", SourceKind::Window, "app-window"),
        ];
        div()
            .flex()
            .flex_col()
            .gap(space::LG)
            .children(sections.into_iter().filter_map(|(heading, kind, icon)| {
                let sources: Vec<_> = draft
                    .sources
                    .iter()
                    .enumerate()
                    .filter(|(_, source)| source.kind == kind)
                    .collect();
                (!sources.is_empty()).then(|| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::SM)
                        .child(
                            div()
                                .text_size(text_small())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(muted_foreground())
                                .child(heading),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(space::SM)
                                .children(sources.into_iter().map(|(index, source)| {
                                    let source = source.clone();
                                    div()
                                        .id(("capture-source", index))
                                        .flex()
                                        .flex_col()
                                        .gap(space::XS)
                                        .flex_basis(px(192.))
                                        .flex_grow(1.)
                                        .max_w(px(265.))
                                        .min_w_0()
                                        .border_1()
                                        .border_color(border())
                                        .rounded(radius_md())
                                        .bg(card())
                                        .p(space::XS)
                                        .cursor_pointer()
                                        .hover(|tile| tile.border_color(primary()))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .w_full()
                                                .aspect_ratio(16. / 9.)
                                                .rounded(radius_sm())
                                                .bg(muted())
                                                .child(ui::icon(icon, 28., muted_foreground())),
                                        )
                                        .child(div().truncate().text_size(text_small()).child(source.label.clone()))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.preview_source(source.clone(), window, cx)
                                        }))
                                })),
                        )
                })
            }))
            .child(
                DialogActions::new().child(
                    Button::new("cancel-screen-picker")
                        .label("Cancel")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_screen_picker(cx);
                        })),
                ),
            )
            .into_any_element()
    }

    pub(crate) fn screen_viewer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.screen_panel(false, cx)
    }

    pub(crate) fn floating_screen_viewer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let inline = self.route == Route::Workspace
            && self.room_view == RoomView::Chat
            && self.voice_channel == Some(self.selected_channel);
        if inline || (self.screen.publishing.is_empty() && self.screen.watching.is_empty()) {
            return None;
        }
        self.screen_panel(true, cx)
    }

    fn screen_panel(&self, floating: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.screen.fullscreen.is_some() {
            return None;
        }
        let shares = self
            .screen_snapshot()
            .and_then(|snapshot| snapshot.screens.as_ref())
            .map_or(&[][..], Vec::as_slice);
        let remote: Vec<_> = shares
            .iter()
            .filter(|share| {
                self.screen
                    .scope
                    .as_ref()
                    .is_some_and(|scope| scope.connection != share.connection_id)
                    && (!floating || self.screen.watching.contains_key(&share.producer_id))
            })
            .collect();
        if self.screen.publishing.is_empty() && remote.is_empty() && self.screen.issue.is_none() {
            return None;
        }
        let tiles = self
            .screen
            .publishing
            .keys()
            .copied()
            .map(|id| Tile::Own(id))
            .chain(remote.iter().map(|share| Tile::Remote(share.producer_id.clone())))
            .collect::<Vec<_>>();
        let has_hidden = tiles.iter().any(|tile| self.screen.hidden.contains(tile));
        let visible = tiles.into_iter().filter(|tile| !self.screen.hidden.contains(tile)).collect::<Vec<_>>();
        let can_spotlight = !floating && visible.len() > 1;
        let spotlight = self.screen.spotlight.as_ref().filter(|tile| {
            can_spotlight && visible.contains(tile) && self.screen_tile_has_video(tile)
        });
        Some(
            div()
                .id("screen-shares")
                .flex()
                .flex_col()
                .flex_none()
                .gap(space::SM)
                .p(space::MD)
                .max_h(relative(0.52))
                .overflow_y_scroll()
                .when(floating, |panel| {
                    panel
                        .absolute()
                        .right(space::LG)
                        .bottom(space::LG)
                        .w(px(360.))
                        .shadow(shadow_floating())
                })
                .when(!floating, |panel| panel.mx(px(8.)).mt(px(8.)))
                .rounded(radius_md())
                .border_1()
                .border_color(border())
                .bg(card())
                .child(
                    div().flex().items_center().justify_between().gap(space::SM)
                        .child(div().text_size(text_heading()).font_weight(FontWeight::SEMIBOLD).child("Screen shares"))
                        .when(has_hidden, |row| row.child(Button::new("show-hidden-screen-shares").small().ghost().label("Show hidden shares")
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.screen.hidden.clear();
                                cx.notify();
                            })))),
                )
                .when_some(spotlight, |panel, tile| panel.children(self.screen_tile(tile.clone(), shares, false, can_spotlight, cx)))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(space::SM)
                        .children(visible.into_iter().filter(|tile| Some(tile) != spotlight)
                            .filter_map(|tile| self.screen_tile(tile, shares, false, can_spotlight, cx))),
                )
                .when_some(self.screen.issue.clone(), |body, error| {
                    body.child(ui::form_error(error))
                })
                .into_any_element(),
        )
    }

    pub(crate) fn screen_fullscreen(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let fullscreen = self.screen.fullscreen.as_ref()?;
        let shares = self
            .screen_snapshot()
            .and_then(|snapshot| snapshot.screens.as_ref())
            .map_or(&[][..], Vec::as_slice);
        let Some(tile) = self.screen_tile(fullscreen.tile.clone(), shares, true, false, cx) else {
            cx.defer_in(window, |this, window, cx| {
                this.exit_screen_fullscreen(window, cx);
            });
            return None;
        };
        Some(
            div()
                .id("screen-fullscreen")
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .occlude()
                .bg(background())
                .p(space::MD)
                .gap(space::SM)
                .child(
                    div().flex().justify_end().child(
                        Button::new("exit-screen-fullscreen")
                            .small()
                            .label("Exit fullscreen")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.exit_screen_fullscreen(window, cx);
                            })),
                    ),
                )
                .child(tile)
                .into_any_element(),
        )
    }

    fn screen_tile(
        &self,
        tile: Tile,
        shares: &[ScreenShare],
        expanded: bool,
        can_spotlight: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (title, frame, state, viewers, trail, error) = match &tile {
            Tile::Own(id) => {
                let share = self.screen.publishing.get(id)?;
                let active = match &share.status {
                    ShareStatus::Live { producer_id, .. } => {
                        shares.iter().find(|entry| entry.producer_id == *producer_id)
                    }
                    _ => None,
                };
                let number = active.and_then(|entry| entry.screen_number).unwrap_or(1);
                let title = if number > 1 {
                    format!("Your screen {number}")
                } else {
                    "Your screen".into()
                };
                let connecting = matches!(share.status, ShareStatus::Connecting).then_some("Connecting screen share…");
                let id = *id;
                let stop = IconButton::new(("stop-screen-share", id), "square")
                    .tooltip("Stop sharing")
                    .on_click(cx.listener(move |this, _, window, cx| this.stop_screen_publication(id, window, cx)));
                let video = (!self.screen.preview_hidden).then(|| share.preview.video.clone());
                let state = if self.screen.preview_hidden {
                    Some("Preview hidden while Korero isn’t in focus.")
                } else {
                    connecting
                };
                (
                    title,
                    video,
                    state,
                    active.map(|entry| entry.viewer_count),
                    stop.into_any_element(),
                    None,
                )
            }
            Tile::Remote(id) => {
                let share = shares.iter().find(|share| &share.producer_id == id)?.clone();
                let title = self.screen_title(&share);
                let watching = self.screen.watching.get(id);
                let video = watching.map(|entry| entry.view.clone());
                if expanded && video.is_none() {
                    return None;
                }
                let audio = if share.audio_producer_id.is_some() {
                    watching.map(|entry| {
                        let tile = tile.clone();
                        IconButton::new(
                            ElementId::Name(format!("screen-audio-{id}").into()),
                            if entry.audio.muted { "volume-x" } else { "volume-2" },
                        )
                        .tooltip(if entry.audio.muted { "Unmute stream" } else { "Mute stream" })
                        .on_click(cx.listener(move |this, _, _, cx| this.edit_screen_audio(&tile, |audio| audio.muted = !audio.muted, cx)))
                    })
                } else {
                    None
                };
                let disabled = !self
                    .screen_snapshot()
                    .and_then(|view| view.me())
                    .is_some_and(|member| member.can_receive());
                let button = Button::new(ElementId::Name(format!("watch-screen-{id}").into()))
                    .small()
                    .icon(if watching.is_some() { "x" } else { "monitor" })
                    .label(if watching.is_some() { "Stop watching" } else { "Watch" })
                    .disabled(disabled)
                    .on_click(cx.listener(move |this, _, window, cx| this.toggle_screen_watch(share.clone(), window, cx)));
                let trail = div().flex().items_center().gap(space::XS).children(audio).child(button);
                (
                    title,
                    video,
                    None,
                    Some(shares.iter().find(|share| &share.producer_id == id)?.viewer_count),
                    trail.into_any_element(),
                    self.screen.stream_errors.get(id).cloned(),
                )
            }
        };
        let has_video = frame.is_some();
        let fullscreen = if !expanded && has_video {
            let button_id: SharedString = match &tile {
                Tile::Own(id) => format!("screen-fullscreen-own-{id}").into(),
                Tile::Remote(id) => format!("screen-fullscreen-{id}").into(),
            };
            Some(
                IconButton::new(ElementId::Name(button_id), "maximize")
                    .tooltip("Fullscreen")
                    .on_click(cx.listener({
                        let tile = tile.clone();
                        move |this, _, window, cx| this.fullscreen_screen(tile.clone(), window, cx)
                    })),
            )
        } else {
            None
        };
        Some(
            ContextMenu::new(match &tile {
                Tile::Own(id) => format!("screen-menu-own-{id}"),
                Tile::Remote(id) => format!("screen-menu-{id}"),
            })
                .menu(self.screen_tile_menu(tile, shares, expanded, can_spotlight && has_video, cx))
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(240.))
                .min_h_0()
                .rounded(radius_sm())
                .border_1()
                .border_color(border())
                .bg(background())
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(space::XS)
                        .px(space::SM)
                        .py(space::XS)
                        .when(viewers.is_some(), |row| {
                            row.child(div().flex_none().size(px(7.)).rounded_full().bg(success()))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(text_small())
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .when_some(viewers, |row, count| {
                            row.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(space::XS)
                                    .text_size(text_caption())
                                    .text_color(muted_foreground())
                                    .child(ui::icon("users", 14., muted_foreground()))
                                    .child(count.to_string()),
                            )
                        })
                        .children(fullscreen)
                        .child(trail),
                )
                .when_some(frame, |tile, frame| {
                    tile.child(
                        stage(frame)
                            .when(expanded, |video| video.flex_1().min_h_0())
                            .when(!expanded, |video| video.aspect_ratio(16. / 9.).max_h(px(260.))),
                    )
                })
                .when_some(state, |tile, state| {
                    tile.child(div().p(space::SM).child(Hint::new(state)))
                })
                .when_some(error, |tile, error| {
                    tile.child(div().p(space::SM).child(ui::form_error(error)))
                })
                .into_any_element(),
        )
    }

    fn screen_tile_has_video(&self, tile: &Tile) -> bool {
        match tile {
            Tile::Own(id) => self.screen.publishing.contains_key(id) && !self.screen.preview_hidden,
            Tile::Remote(id) => self.screen.watching.contains_key(id),
        }
    }

    fn screen_tile_menu(&self, tile: Tile, shares: &[ScreenShare], fullscreen: bool, can_spotlight: bool, cx: &mut Context<Self>) -> Menu {
        let mut menu = Menu::new();
        if let Some(audio) = self.screen_tile_audio(&tile) {
            let (muted_label, active_label, volume_label) = match tile {
                Tile::Own(_) => ("Unmute share audio", "Mute share audio", "Volume viewers hear"),
                Tile::Remote(_) => ("Unmute stream", "Mute stream", "Stream volume"),
            };
            let mute_tile = tile.clone();
            let volume_tile = tile.clone();
            menu = menu.item(MenuItem::new(if audio.muted { muted_label } else { active_label }, cx.listener(move |app, _, _, cx| {
                app.edit_screen_audio(&mute_tile, |audio| audio.muted = !audio.muted, cx);
            })).icon(if audio.muted { "volume-2" } else { "volume-x" }).keep_open())
                .custom(VolumeSlider {
                    label: volume_label,
                    value: audio.volume,
                    max: 100,
                    on_change: cx.listener(move |app, level: &u32, _, cx| {
                        app.edit_screen_audio(&volume_tile, |audio| audio.volume = *level, cx);
                    }),
                }).separator();
        }
        if !fullscreen {
            if can_spotlight {
                let spotlight = self.screen.spotlight.as_ref() == Some(&tile);
                let focus = tile.clone();
                menu = menu.item(MenuItem::new(if spotlight { "Back to grid" } else { "Spotlight" }, cx.listener(move |app, _, _, cx| {
                    app.screen.spotlight = (app.screen.spotlight.as_ref() != Some(&focus)).then(|| focus.clone());
                    cx.notify();
                })).icon("maximize"));
            }
            if self.screen_tile_has_video(&tile) {
                let focus = tile.clone();
                menu = menu.item(MenuItem::new("Fullscreen", cx.listener(move |app, _, window, cx| app.fullscreen_screen(focus.clone(), window, cx)))
                    .icon("maximize"));
            }
            let hide = tile.clone();
            menu = menu.item(MenuItem::new("Hide share", cx.listener(move |app, _, window, cx| {
                app.screen.hidden.insert(hide.clone());
                app.clear_screen_tile_focus(&hide, window, cx);
                cx.notify();
            })).icon("eye-off")).separator();
        }
        match tile {
            Tile::Own(id) => menu.item(MenuItem::new("Stop sharing", cx.listener(move |app, _, window, cx| app.stop_screen_publication(id, window, cx)))
                .icon("square")),
            Tile::Remote(id) => {
                let Some(share) = shares.iter().find(|share| share.producer_id == id).cloned() else { return menu };
                let watching = self.screen.watching.contains_key(&id);
                let disabled = !watching && !self.screen_snapshot().and_then(|view| view.me()).is_some_and(|member| member.can_receive());
                menu.item(MenuItem::new(if watching { "Stop watching" } else { "Watch" }, cx.listener(move |app, _, window, cx| {
                    app.toggle_screen_watch(share.clone(), window, cx);
                })).icon(if watching { "x" } else { "monitor" }).disabled(disabled))
            }
        }
    }

    fn screen_title(&self, share: &ScreenShare) -> String {
        let presenter = self
            .screen_snapshot()
            .and_then(|snapshot| {
                snapshot
                    .members
                    .iter()
                    .find(|member| member.connection_id == share.connection_id)
            })
            .map(|member| member.display_name.as_str())
            .unwrap_or("Channel member");
        match share.screen_number {
            Some(number) if number > 1 => format!("{presenter}’s screen {number}"),
            _ => format!("{presenter}’s screen"),
        }
    }
}

fn stage(video: Entity<Video>) -> Div {
    div().w_full().overflow_hidden().bg(gpui::rgb(0x111111)).child(video)
}
