use crate::i18n::{t, t_with};
use gpui::{
    div, prelude::*, px, AnyElement, Context, Div, Entity, FontWeight, Pixels, Window,
};
use korero_client::ScreenShare;
use korero_screen::{ShareStatus, SourceKind};

use crate::{
    app::{KoreroApp, RoomView, Route, SliderKind, TextField},
    components::{Button, Checkbox, ContextMenu, DialogActions, Field, Hint, Menu, MenuItem, Select, VolumeSlider},
    theme::*,
    ui,
};

use super::{video::Video, Tile};

const HEIGHTS: [Option<u32>; 6] = [None, Some(360), Some(480), Some(720), Some(1080), Some(1440)];
const FPS: [u32; 4] = [5, 15, 30, 60];
const AUDIO_BITRATES: [u32; 6] = [64, 96, 128, 192, 256, 320];
const SHARE_GAP: Pixels = px(8.);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Viewer {
    Inline,
    Floating,
    Popout,
}

#[derive(Clone, Copy)]
enum TileLayout {
    Grid(Pixels),
    Thumbnail,
    Fullscreen,
}

enum TileDisplay {
    Video(Entity<Video>),
    Message(&'static str),
    Available(ScreenShare),
}

fn tile_button(id: &'static str, icon: &'static str) -> Button {
    Button::new(id).small().ghost().w(sizes::CONTROL_SMALL).px_0().icon(icon).icon_color(muted_foreground())
}

fn share_columns(width: Pixels, tiles: usize) -> u16 {
    let fitted = ((width + SHARE_GAP) / (px(272.) + SHARE_GAP)).floor() as u16;
    fitted.max(1).min(u16::try_from(tiles).unwrap_or(u16::MAX).max(1))
}

fn selected<T: PartialEq>(values: &[T], value: &T) -> Option<usize> {
    values.iter().position(|entry| entry == value)
}

impl KoreroApp {
    pub(crate) fn screen_share_button(&self, cx: &mut Context<Self>) -> Button {
        let blocker = self.live.as_ref().and(self.screen_share_blocker());
        Button::new("share-screen")
            .icon("monitor-up")
            .label(if self.screen.publishing.is_empty() {
                t("screen.share.screenshare")
            } else {
                t("screen.share.another")
            })
            .tooltip(blocker.unwrap_or(t("screen.share.shareScreen")))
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
            t("native.screen.view.shareApplicationAudio")
        } else {
            t("native.screen.view.shareSystemAudio")
        };
        let error = draft.error.clone();
        let choose_source = Button::new("choose-screen-source")
            .icon("monitor")
            .label(if opening {
                t("screen.share.openingPicker")
            } else if preview.is_some() {
                t("screen.share.changeSource")
            } else {
                t("screen.share.chooseSource")
            })
            .disabled(opening)
            .on_click(cx.listener(|this, _, window, cx| this.choose_screen_source(window, cx)));
        let resolution = Select::new(
            "screen-resolution",
            HEIGHTS.map(|height| height.map_or(t("screen.share.sourceResolution").into(), |height| format!("{height}p"))),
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
                    .child(div().flex_1().min_w_0().child(Field::new(t("screen.share.resolution"), resolution)))
                    .child(div().flex_1().min_w_0().child(Field::new(t("screen.share.frameRate"), fps)))
                    .child(div().flex_1().min_w_0().child(Field::new(
                        t("screen.share.videoBitrate"),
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
                body.child(Field::new(t("screen.share.audioBitrate"), audio))
                    .child(self.slider_control(SliderKind::ScreenVolume, t("screen.share.audioVolume"), cx))
                    .child(Hint::new(if cfg!(target_os = "linux") {
                        t("native.screen.view.sharesDefaultOutputIncludingAny")
                    } else if application_audio {
                        t("native.screen.view.sharesAudioFromSelectedWindows")
                    } else {
                        t("screen.share.allAudioHint")
                    }))
            })
            .when_some(error, |body, error| body.child(ui::form_error(error)))
            .child(
                DialogActions::new()
                    .child(
                        Button::new("cancel-screen")
                            .label(t("common.cancel"))
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    )
                    .child(
                        Button::new("start-screen")
                            .primary()
                            .label(t("native.screen.view.startSharing"))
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
            (t("capture.screens"), SourceKind::Display, "monitor"),
            (t("capture.windows"), SourceKind::Window, "app-window"),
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
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.preview_source(source.clone(), cx)
                                        }))
                                })),
                        )
                })
            }))
            .child(
                DialogActions::new().child(
                    Button::new("cancel-screen-picker")
                        .label(t("common.cancel"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_screen_picker(cx);
                        })),
                ),
            )
            .into_any_element()
    }

    pub(crate) fn screen_viewer(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let width = window.viewport_size().width - px(self.rail_width() + self.channel_width() + 2.);
        self.screen_panel(Viewer::Inline, width, window, cx)
    }

    pub(crate) fn floating_screen_viewer(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let inline = self.route == Route::Workspace
            && self.room_view == RoomView::Chat
            && self.voice_channel == Some(self.selected_channel);
        if inline || self.screen.popout.is_some() || (self.screen.publishing.is_empty() && self.screen.watching.is_empty()) {
            return None;
        }
        let width = px(576.).min(window.viewport_size().width - space::LG * 2.);
        self.screen_panel(Viewer::Floating, width, window, cx)
    }

    pub(super) fn screen_panel(&self, viewer: Viewer, width: Pixels, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.screen.fullscreen.as_ref().is_some_and(|view| view.window == window.window_handle().window_id()) {
            return None;
        }
        let floating = viewer == Viewer::Floating;
        let popped_out = viewer == Viewer::Popout;
        let shares = self.screen_snapshot().and_then(|snapshot| snapshot.screens.as_ref()).map_or(&[][..], Vec::as_slice);
        let remote = shares.iter().filter(|share| {
            self.screen.scope.as_ref().is_some_and(|scope| scope.connection != share.connection_id)
                && (!floating || self.screen.watching.contains_key(&share.producer_id))
        });
        let tiles = self.screen.publishing.keys().copied().map(Tile::Own)
            .chain(remote.map(|share| Tile::Remote(share.producer_id.clone())))
            .collect::<Vec<_>>();
        if tiles.is_empty() && self.screen.issue.is_none() && !popped_out {
            return None;
        }
        let has_hidden = tiles.iter().any(|tile| self.screen.hidden.contains(tile));
        let visible: Vec<_> = tiles.into_iter().filter(|tile| !self.screen.hidden.contains(tile)).collect();
        let can_spotlight = !floating && visible.len() > 1;
        let spotlight = self.screen.spotlight.as_ref().filter(|tile| {
            can_spotlight && visible.contains(tile) && self.screen_tile_has_video(tile)
        });
        let height = window.viewport_size().height;
        let max_video_height = height * if popped_out { 0.72 } else { 0.32 };
        let columns = share_columns(width - ui_gap() * 2., visible.len());
        let inline_placeholder = !popped_out && self.screen.popout.is_some();
        let header = div().flex().flex_none().items_center().gap(space::SM).px(ui_gap()).py(space::XS)
            .child(div().flex_1().min_w_0().truncate().text_size(text_small()).font_weight(FontWeight::SEMIBOLD).child(t("screen.viewer.title")))
            .when(has_hidden && !inline_placeholder, |row| row.child(Button::new("show-hidden-screen-shares").small().ghost().label(t("native.screen.view.showHiddenShares"))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.screen.hidden.clear();
                    cx.notify();
                }))))
            .when(spotlight.is_some() && !inline_placeholder, |row| row.child(Button::new("screen-back-to-grid").small().label(t("screen.viewer.backToGrid"))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.screen.spotlight = None;
                    cx.notify();
                }))))
            .when(!popped_out && !inline_placeholder && (!self.screen.publishing.is_empty() || !self.screen.watching.is_empty()), |row| {
                row.child(Button::new("pop-out-screen-shares").small().icon("external-link").label(t("screen.viewer.popOut"))
                    .tooltip(t("native.screen.view.openScreenSharesInSeparate"))
                    .on_click(cx.listener(|app, _, window, cx| app.pop_out_screen_shares(window, cx))))
            })
            .when(popped_out, |row| row.child(Button::new("return-screen-shares").small().label(t("screenPopout.returnToApp"))
                .on_click(cx.listener(|app, _, _, cx| app.close_screen_popout(cx)))));

        let body = div().id("screen-share-grid-scroll").flex().flex_col().min_h_0().gap(SHARE_GAP)
            .px(ui_gap()).pb(SHARE_GAP).overflow_y_scroll();
        let body = if inline_placeholder {
            body.child(div().flex().items_center().flex_wrap().gap(space::SM)
                .child(div().flex_1().min_w_0().child(Hint::new(t("screen.viewer.openElsewhere"))))
                .child(Button::new("focus-screen-shares").small().label(t("screen.viewer.showWindow"))
                    .on_click(cx.listener(|app, _, _, cx| app.focus_screen_popout(cx)))))
        } else if let Some(spotlight) = spotlight {
            body.children(self.screen_tile(spotlight, shares, TileLayout::Grid(height * if popped_out { 0.72 } else { 0.38 }), true, cx))
                .child(div().id("screen-share-strip").flex().flex_none().gap(SHARE_GAP).overflow_x_scroll()
                    .children(visible.iter().filter(|tile| *tile != spotlight)
                        .filter_map(|tile| self.screen_tile(tile, shares, TileLayout::Thumbnail, true, cx))))
        } else {
            body.child(div().grid().grid_cols(columns).gap(SHARE_GAP).flex_none()
                .children(visible.iter().filter_map(|tile| self.screen_tile(tile, shares, TileLayout::Grid(max_video_height), can_spotlight, cx))))
                .when(popped_out && visible.is_empty() && !has_hidden, |body| body.child(Hint::new(t("native.screen.view.noActiveScreenShares"))))
        };
        Some(
            div().id("screen-shares").flex().flex_col().flex_none().bg(background())
                .when(!popped_out, |panel| panel.max_h(height * 0.52))
                .when(floating, |panel| panel.absolute().right(space::LG).bottom(space::LG).w(width)
                    .rounded(radius_md()).border_1().border_color(border()).shadow(shadow_floating()))
                .when(viewer == Viewer::Inline, |panel| panel.border_b_1().border_color(border()))
                .when(popped_out, |panel| panel.flex_1().min_h_0())
                .child(header)
                .child(body)
                .when_some(self.screen.issue.clone(), |body, error| {
                    body.child(div().mx(ui_gap()).mb(SHARE_GAP).child(ui::form_error(error)))
                })
                .into_any_element(),
        )
    }

    pub(crate) fn screen_fullscreen(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let fullscreen = self.screen.fullscreen.as_ref().filter(|view| view.window == window.window_handle().window_id())?;
        let shares = self
            .screen_snapshot()
            .and_then(|snapshot| snapshot.screens.as_ref())
            .map_or(&[][..], Vec::as_slice);
        let Some(tile) = self.screen_tile(&fullscreen.tile, shares, TileLayout::Fullscreen, false, cx) else {
            let app = cx.weak_entity();
            window.defer(cx, move |window, cx| {
                let _ = app.update(cx, |app, cx| app.exit_screen_fullscreen(window, cx));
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
                            .label(t("screen.viewer.exitFullscreen"))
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
        tile: &Tile,
        shares: &[ScreenShare],
        layout: TileLayout,
        can_spotlight: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let expanded = matches!(layout, TileLayout::Fullscreen);
        let thumbnail = matches!(layout, TileLayout::Thumbnail);
        let (title, display, viewers, stop, error) = match tile {
            Tile::Own(id) => {
                let share = self.screen.publishing.get(id)?;
                let (number, viewers) = match &share.status {
                    ShareStatus::Live { producer_id, .. } => {
                        let entry = shares.iter().find(|entry| entry.producer_id == *producer_id);
                        (entry.and_then(|entry| entry.screen_number).unwrap_or(1), Some(entry.map_or(0, |entry| entry.viewer_count)))
                    }
                    _ => (1, None),
                };
                let title = if number > 1 { t_with("screen.share.yourScreenNumbered", &[("number", &number)]) } else { t("screen.share.yourScreen").into() };
                let id = *id;
                let stop = tile_button("stop-screen-share", "square").tooltip(t("screen.viewer.stopSharing"))
                    .on_click(cx.listener(move |this, _, window, cx| this.stop_screen_publication(id, window, cx)));
                let display = if self.screen.preview_hidden {
                    if viewers.is_some() {
                        TileDisplay::Message(t("screen.viewer.backgroundPreview"))
                    } else {
                        TileDisplay::Message(t("screen.share.connecting"))
                    }
                } else {
                    TileDisplay::Video(share.preview.video.clone())
                };
                (title, display, viewers, Some(stop), None)
            }
            Tile::Remote(id) => {
                let share = shares.iter().find(|share| &share.producer_id == id)?;
                let (display, stop) = match self.screen.watching.get(id) {
                    Some(watching) => {
                        let share = share.clone();
                        let stop = tile_button("stop-watching-screen", "x").tooltip(t("screenPopout.stopWatching"))
                            .on_click(cx.listener(move |this, _, window, cx| this.toggle_screen_watch(share.clone(), window, cx)));
                        (TileDisplay::Video(watching.view.clone()), Some(stop))
                    }
                    None if expanded => return None,
                    None => (TileDisplay::Available(share.clone()), None),
                };
                (self.screen_title(share), display, Some(share.viewer_count), stop, self.screen.stream_errors.get(id).cloned())
            }
        };
        let has_video = matches!(display, TileDisplay::Video(_));
        let audio = self.screen_tile_audio(tile);
        let header = div().flex().flex_none().items_center().gap(space::XS).px(space::SM).min_h(px(34.))
            .when_some(viewers, |row, _| row.child(div().flex_none().size(px(7.)).rounded_full().bg(destructive())))
            .child(div().flex_1().min_w_0().truncate().text_size(text_small()).font_weight(FontWeight::SEMIBOLD).child(title.clone()))
            .when_some(viewers.filter(|_| !thumbnail), |row, count| row.child(
                div().flex().flex_none().items_center().gap(space::XXS).text_size(text_caption()).text_color(muted_foreground())
                    .child(ui::icon("users", 14., muted_foreground())).child(count.to_string()),
            ))
            .when(!expanded && !thumbnail, |row| {
                let hide = tile.clone();
                row.child(tile_button("hide-screen-share", "eye-off").tooltip(t("native.screen.view.hideShare"))
                    .on_click(cx.listener(move |app, _, window, cx| app.hide_screen_tile(&hide, window, cx))))
            })
            .when(!expanded && !thumbnail && has_video, |row| {
                let focus = tile.clone();
                row.child(tile_button("fullscreen-screen-share", "maximize").tooltip(t("screen.viewer.fullscreenInApp"))
                    .on_click(cx.listener(move |app, _, window, cx| app.fullscreen_screen(focus.clone(), window, cx))))
            })
            .when_some(audio.filter(|_| !thumbnail), |row, audio| {
                let tile = tile.clone();
                row.child(tile_button("mute-screen-share", if audio.muted { "volume-x" } else { "volume-2" })
                    .tooltip(if audio.muted { t("native.screen.view.unmuteStream") } else { t("native.screen.view.muteStream") })
                    .on_click(cx.listener(move |app, _, _, cx| app.edit_screen_audio(&tile, |audio| audio.muted = !audio.muted, cx))))
            })
            .when(!thumbnail, |row| row.children(stop));

        let stage = div().id("screen-tile-stage").relative().w_full().overflow_hidden().bg(gpui::rgb(0x111111))
            .map(|stage| match layout {
                TileLayout::Grid(max_height) => stage.aspect_ratio(16. / 9.).max_h(max_height),
                TileLayout::Thumbnail => stage.aspect_ratio(16. / 9.).max_h(px(104.)),
                TileLayout::Fullscreen => stage.flex_1().min_h_0(),
            });
        let stage = match display {
            TileDisplay::Video(video) => stage.child(div().absolute().inset_0().child(video))
                .when(!expanded, |stage| {
                    let tile = tile.clone();
                    stage.cursor_pointer()
                        .on_click(cx.listener(move |app, _, window, cx| {
                            if can_spotlight {
                                app.toggle_screen_spotlight(&tile, cx);
                            } else {
                                app.fullscreen_screen(tile.clone(), window, cx);
                            }
                        }))
                }),
            TileDisplay::Message(message) => stage.bg(gpui::rgb(0x1d1d1d)).child(
                div().absolute().inset_0().flex().items_center().justify_center().p(space::SM)
                    .text_center().text_size(text_small()).text_color(gpui::white().opacity(0.72)).child(message),
            ),
            TileDisplay::Available(share) => {
                let can_watch = self.screen_snapshot().and_then(|view| view.me()).is_some_and(|member| member.can_receive());
                stage.child(div().id("join-screen-share").absolute().inset_0().flex().flex_col().items_center().justify_center()
                    .gap(space::SM).p(space::XS).bg(muted())
                    .when(!can_watch, |button| button.opacity(0.55))
                    .when(can_watch, |button| button.cursor_pointer().hover(|style| style.bg(control_hover()))
                        .on_click(cx.listener(move |app, _, window, cx| app.toggle_screen_watch(share.clone(), window, cx))))
                    .child(div().flex().flex_none().size(px(34.)).items_center().justify_center().rounded_full().border_1().border_color(input())
                        .child(ui::icon("play", 16., primary())))
                    .child(div().text_size(text_small()).font_weight(FontWeight::SEMIBOLD).child(t("native.screen.view.joinStream")))
                    .when(!thumbnail, |button| button.child(div().truncate().max_w_full().text_size(text_caption())
                        .text_color(muted_foreground()).child(t_with("screen.viewer.watchLive", &[("name", &title)])))))
            }
        };
        Some(ContextMenu::new(match tile {
            Tile::Own(id) => format!("screen-menu-own-{id}"),
            Tile::Remote(id) => format!("screen-menu-{id}"),
        })
            .menu(self.screen_tile_menu(tile.clone(), shares, expanded, can_spotlight && has_video, cx))
            .flex().flex_col().min_w_0().min_h_0()
            .when(thumbnail, |tile| tile.flex_none().w(px(176.)))
            .when(expanded, |tile| tile.flex_1())
            .rounded(radius_md()).border_1().border_color(border()).bg(card()).overflow_hidden()
            .child(header).child(stage)
            .when_some(error, |tile, error| tile.child(div().p(space::SM).child(ui::form_error(error))))
            .into_any_element())
    }

    fn toggle_screen_spotlight(&mut self, tile: &Tile, cx: &mut Context<Self>) {
        self.screen.spotlight = (self.screen.spotlight.as_ref() != Some(tile)).then(|| tile.clone());
        cx.notify();
    }

    fn hide_screen_tile(&mut self, tile: &Tile, window: &Window, cx: &mut Context<Self>) {
        self.screen.hidden.insert(tile.clone());
        self.clear_screen_tile_focus(tile, window, cx);
        cx.notify();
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
                Tile::Own(_) => (t("native.screen.view.unmuteShareAudio"), t("native.screen.view.muteShareAudio"), t("screen.share.audioVolume")),
                Tile::Remote(_) => (t("native.screen.view.unmuteStream"), t("native.screen.view.muteStream"), t("native.screen.view.streamVolume")),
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
                menu = menu.item(MenuItem::new(if spotlight { t("screen.viewer.backToGrid") } else { t("native.screen.view.spotlight") }, cx.listener(move |app, _, _, cx| {
                    app.toggle_screen_spotlight(&focus, cx);
                })).icon("maximize"));
            }
            if self.screen_tile_has_video(&tile) {
                let focus = tile.clone();
                menu = menu.item(MenuItem::new(t("screen.viewer.fullscreenInApp"), cx.listener(move |app, _, window, cx| app.fullscreen_screen(focus.clone(), window, cx)))
                    .icon("maximize"));
            }
            let hide = tile.clone();
            menu = menu.item(MenuItem::new(t("native.screen.view.hideShare"), cx.listener(move |app, _, window, cx| {
                app.hide_screen_tile(&hide, window, cx);
            })).icon("eye-off")).separator();
        }
        match tile {
            Tile::Own(id) => menu.item(MenuItem::new(t("screen.viewer.stopSharing"), cx.listener(move |app, _, window, cx| app.stop_screen_publication(id, window, cx)))
                .icon("square")),
            Tile::Remote(id) => {
                let Some(share) = shares.iter().find(|share| share.producer_id == id).cloned() else { return menu };
                let watching = self.screen.watching.contains_key(&id);
                let disabled = !watching && !self.screen_snapshot().and_then(|view| view.me()).is_some_and(|member| member.can_receive());
                menu.item(MenuItem::new(if watching { t("screenPopout.stopWatching") } else { t("native.screen.view.watch") }, cx.listener(move |app, _, window, cx| {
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
            .unwrap_or(t("screen.share.member"));
        match share.screen_number {
            Some(number) if number > 1 => t_with("screen.share.theirScreenNumbered", &[("name", &presenter), ("number", &number)]),
            _ => t_with("screen.share.theirScreen", &[("name", &presenter)]),
        }
    }
}

fn stage(video: Entity<Video>) -> Div {
    div().w_full().overflow_hidden().bg(gpui::rgb(0x111111)).child(video)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_columns_fit_the_room_and_number_of_shares() {
        assert_eq!(share_columns(px(1500.), 1), 1);
        assert_eq!(share_columns(px(551.), 3), 1);
        assert_eq!(share_columns(px(552.), 3), 2);
        assert_eq!(share_columns(px(900.), 5), 3);
        assert_eq!(share_columns(px(220.), 2), 1);
    }
}
