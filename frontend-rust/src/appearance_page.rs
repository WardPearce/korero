//! Settings → Appearance (`routes/settings/appearance/+page.svelte`): themes, frosted glass,
//! window title bar, and the custom theme editor with import and export.

use crate::i18n::{t, t_with};
use std::path::PathBuf;

use gpui::{
    canvas, div, linear_color_stop, linear_gradient, prelude::*, px, relative, AnyElement, Context, Div, ElementId,
    FontWeight, Hsla, IntoElement, MouseButton, MouseDownEvent, PathPromptOptions, SharedString, Stateful,
};

use crate::app::{KoreroApp, Modal, SliderKind, Status, TextField, ThemeEditor, ThemeFilter};
use crate::appearance::{self, export_file_name, new_custom_id};
use crate::theme::{self, color, *};
use crate::ui::{self, Variant};
use crate::window_chrome;

/// Text colours below this contrast against any surface get a warning, as in the web client.
const MIN_CONTRAST: f32 = 4.5;

const SWATCHES: [usize; 7] = [
    color::PRIMARY,
    color::SECONDARY,
    color::ACCENT,
    color::SUCCESS,
    color::DANGER,
    color::WARNING,
    color::INFO,
];

/// Each status colour and its label's translation key.
const STATUSES: [(usize, &str); 4] = [
    (color::SUCCESS, "appearance.colors.success"),
    (color::DANGER, "appearance.colors.danger"),
    (color::WARNING, "appearance.colors.warning"),
    (color::INFO, "appearance.colors.info"),
];

impl KoreroApp {
    // -----------------------------------------------------------------------------------------
    // Actions
    // -----------------------------------------------------------------------------------------

    fn select_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.preview_in_app = false;
        let message = if self.appearance.follow_system {
            let mode = if theme.dark { "dark" } else { "light" };
            t_with("native.appearancePage.setAsYourModeTheme", &[("name", &theme.name), ("mode", &mode)])
        } else {
            t_with("settings.appearance.applied", &[("name", &theme.name)])
        };
        self.update_appearance(Some(message), move |appearance| appearance.select(&theme), cx);
    }

    fn open_editor(&mut self, editor: ThemeEditor, cx: &mut Context<Self>) {
        self.theme_editor = Some(editor);
        self.appearance_status = None;
        self.active_field = None;
        cx.notify();
    }

    /// "Create theme" starts from a copy of the theme on screen.
    fn create_theme(&mut self, cx: &mut Context<Self>) {
        let mut draft = self.appearance.theme_for(self.system_dark).clone();
        draft.name = t_with("settings.appearance.copyName", &[("name", &draft.name)]).chars().take(MAX_NAME_LENGTH).collect();
        self.open_editor(ThemeEditor::new(&draft, None), cx);
    }

    /// "Edit theme" for a custom theme; built-in themes are copied instead.
    fn customize_theme(&mut self, cx: &mut Context<Self>) {
        let shown = self.appearance.theme_for(self.system_dark);
        if self.appearance.is_custom(&shown.id) {
            let editor = ThemeEditor::new(shown, Some(shown.id.clone()));
            self.open_editor(editor, cx);
        } else {
            self.create_theme(cx);
        }
    }

    fn close_editor(&mut self, cx: &mut Context<Self>) {
        self.theme_editor = None;
        self.preview_in_app = false;
        self.active_field = None;
        self.appearance_status = None;
        cx.notify();
    }

    fn save_theme(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.theme_editor else { return };
        let mut theme = editor.draft.clone();
        theme.name = theme.name.trim().to_string();
        let colors_valid = editor.hex.iter().all(|hex| parse_hex(&with_hash(hex)).is_some());
        if theme.name.is_empty() || !colors_valid {
            self.appearance_status = Some(Status::Error(t("settings.appearance.invalidTheme").into()));
            cx.notify();
            return;
        }
        theme.id = editor.editing_id.clone().unwrap_or_else(new_custom_id);
        let message = t_with("settings.appearance.saved", &[("name", &theme.name)]);
        self.theme_editor = None;
        self.preview_in_app = false;
        self.active_field = None;
        self.update_appearance(Some(message), move |appearance| appearance.save_custom(theme.clone()), cx);
    }

    /// Delete the custom theme open in the editor (after the confirmation dialog).
    pub fn delete_edited_theme(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.theme_editor.take().and_then(|editor| editor.editing_id) else { return };
        self.preview_in_app = false;
        self.active_field = None;
        self.update_appearance(Some(t("settings.appearance.deleted").into()), move |appearance| appearance.delete_custom(&id), cx);
    }

    fn import_theme(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("settings.appearance.import").into()),
        });
        cx.spawn(async move |this, cx| {
            let result = paths.await;
            this.update(cx, |this, cx| match result {
                Ok(Ok(Some(paths))) => {
                    let Some(path) = paths.first() else { return };
                    match appearance::import_theme(path) {
                        Ok(theme) => this.open_editor(ThemeEditor::new(&theme, None), cx),
                        Err(error) => {
                            this.appearance_status = Some(Status::Error(error.into()));
                            cx.notify();
                        }
                    }
                }
                Ok(Err(error)) => {
                    this.appearance_status = Some(Status::Error(t_with("native.appearancePage.couldntOpenFilePicker", &[("error", &error)])));
                    cx.notify();
                }
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    fn export_theme(&mut self, cx: &mut Context<Self>) {
        let theme = self.appearance.theme_for(self.system_dark).clone();
        let directory = default_export_directory();
        let path = cx.prompt_for_new_path(&directory, Some(&export_file_name(&theme)));
        cx.spawn(async move |this, cx| {
            let result = path.await;
            this.update(cx, |this, cx| {
                this.appearance_status = match result {
                    Ok(Ok(Some(path))) => match appearance::export_theme(&theme, &path) {
                        Ok(()) => Some(Status::Info(t_with("native.appearancePage.exportedTo", &[("name", &theme.name), ("path", &path.display())]))),
                        Err(_) => Some(Status::Error(t("settings.appearance.exportError").into())),
                    },
                    Ok(Err(error)) => Some(Status::Error(t_with("native.appearancePage.couldntOpenFilePicker", &[("error", &error)]))),
                    _ => return,
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn edit_draft(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Theme)) {
        if let Some(editor) = &mut self.theme_editor {
            edit(&mut editor.draft);
            cx.notify();
        }
    }

    // -----------------------------------------------------------------------------------------
    // Controls
    // -----------------------------------------------------------------------------------------

    /// A text input that takes focus when clicked.
    fn text_field(&self, field: TextField, id: impl Into<ElementId>, value: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        ui::text_input(id, value, "", self.active_field == Some(field), self.is_selected_all(field)).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                this.active_field = Some(field);
                this.selected_all = None;
                window.focus(&this.focus, cx);
                cx.stop_propagation();
                cx.notify();
            }),
        )
    }

    /// A labelled slider that can be clicked or dragged.
    pub fn slider_control(&mut self, kind: SliderKind, label: &str, cx: &mut Context<Self>) -> Div {
        let (min, max, _) = kind.range();
        let (value, shown) = self.slider_value(kind);
        let id = SharedString::from(format!("{kind:?}-slider"));
        let bounds = self.slider_bounds(kind);
        let enabled = match kind {
            SliderKind::SpeechSpeed => self.notifications.preferences.speech.enabled,
            SliderKind::PictureZoom => !self.live.as_ref().is_some_and(|live| live.account.picture_busy),
            _ => true,
        };
        let track = div()
            .id(id)
            .relative()
            .w_full()
            .child(if kind == SliderKind::ActivityThreshold {
                // The live level is 0..1 on the same scale as the threshold percentage.
                let level = self.audio_ui.preview.as_ref().map(|p| p.state.level);
                ui::threshold_slider((value - min) / (max - min), level.map(|l| (l * 100. - min) / (max - min)))
            } else {
                ui::slider((value - min) / (max - min))
            })
            .child(canvas(move |area, _, _| bounds.set(area), |_, _, _, _| {}).absolute().size_full())
            .when(enabled, |track| track.cursor_pointer().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.dragging = Some(kind);
                        this.drag_slider(kind, event.position.x, cx);
                    }),
            ));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .font_weight(FontWeight::MEDIUM)
                    .child(label.to_string())
                    .child(div().text_color(muted_foreground()).text_size(text_caption()).child(shown)),
            )
            .child(track)
    }

    // -----------------------------------------------------------------------------------------
    // Page
    // -----------------------------------------------------------------------------------------

    pub fn appearance_page(&mut self, custom_title_bar: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let editing = self.theme_editor.is_some();
        let actions = div()
            .flex()
            .gap(px(8.))
            .child(
                ui::button_with("theme-import", Variant::Outline, Some("upload"), t("settings.appearance.import"))
                    .when(editing, |this| this.opacity(0.5))
                    .when(!editing, |this| this.on_click(cx.listener(|this, _, _, cx| this.import_theme(cx)))),
            )
            .child(
                ui::button_with("theme-create", Variant::Default, Some("plus"), t("settings.appearance.createTheme"))
                    .when(editing, |this| this.opacity(0.5))
                    .when(!editing, |this| this.on_click(cx.listener(|this, _, _, cx| this.create_theme(cx)))),
            )
            .into_any_element();

        let mut cards = vec![self.current_theme_card(custom_title_bar, cx).into_any_element()];
        if editing {
            cards.push(self.editor_card(cx).into_any_element());
        }
        if !self.appearance.custom.is_empty() {
            let tiles: Vec<AnyElement> =
                self.appearance.custom.clone().into_iter().map(|theme| self.theme_tile(theme, cx).into_any_element()).collect();
            cards.push(
                ui::card()
                    .child(ui::card_title(t("settings.appearance.myThemes")))
                    .child(div().flex().flex_wrap().gap(px(12.)).children(tiles))
                    .into_any_element(),
            );
        }
        cards.push(self.built_in_gallery(cx).into_any_element());

        crate::components::Page::new("palette", t("settings.appearance.title")).id("appearance-content").action(actions).children(cards)
    }

    fn current_theme_card(&mut self, custom_title_bar: bool, cx: &mut Context<Self>) -> Div {
        let shown = self.appearance.theme_for(self.system_dark).clone();
        let custom = self.appearance.is_custom(&shown.id);
        let editing = self.theme_editor.is_some();
        let glass = self.appearance.glassmorphism;
        let following = self.appearance.follow_system;
        let native_title_bar = self.appearance.native_title_bar;

        let status = match &self.appearance_status {
            Some(Status::Info(message)) => Some(message.clone()),
            _ => None,
        };
        let error = match &self.appearance_status {
            Some(Status::Error(message)) if !editing => Some(message.clone()),
            _ => None,
        };

        let details = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(10.))
            .flex_1()
            .min_w(px(240.))
            .child(div().text_size(text_small()).font_weight(FontWeight::SEMIBOLD).text_color(muted_foreground()).child(t("settings.appearance.currentTheme")))
            .child(div().text_size(text_body() * 2.).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.1)).child(shown.name.clone()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        ui::button_with("theme-customize", Variant::Outline, Some("pencil"), if custom { t("settings.appearance.editTheme") } else { t("settings.appearance.customize") })
                            .when(editing, |this| this.opacity(0.5))
                            .when(!editing, |this| this.on_click(cx.listener(|this, _, _, cx| this.customize_theme(cx)))),
                    )
                    .child(
                        ui::button_with("theme-export", Variant::Ghost, Some("download"), t("settings.appearance.export"))
                            .on_click(cx.listener(|this, _, _, cx| this.export_theme(cx))),
                    ),
            )
            .child(ui::checkbox("follow-system", t("settings.appearance.followSystem"), following).on_click(cx.listener(
                |this, _, _, cx| {
                    let system_dark = this.system_dark;
                    let follow = !this.appearance.follow_system;
                    this.update_appearance(None, move |appearance| appearance.set_follow_system(follow, system_dark), cx);
                },
            )))
            .child(ui::checkbox("frosted-glass", t("settings.appearance.frostedGlass"), glass).on_click(cx.listener(|this, _, _, cx| {
                let enabled = !this.appearance.glassmorphism;
                this.update_appearance(None, move |appearance| appearance.glassmorphism = enabled, cx);
            })))
            .when(glass, |this| {
                this.child(div().w(px(288.)).max_w_full().child(self.slider_control(SliderKind::GlassIntensity, t("settings.appearance.glassIntensity"), cx)))
            })
            .when(window_chrome::SUPPORTS_TITLE_BAR_PREFERENCE, |this| {
                this.child(ui::checkbox("native-title-bar", t("settings.appearance.nativeTitleBar"), native_title_bar).on_click(cx.listener(
                    |this, _, window, cx| {
                        let native = !this.appearance.native_title_bar;
                        this.update_appearance(None, move |appearance| appearance.native_title_bar = native, cx);
                        window_chrome::apply_preference(window, native, cx);
                    },
                )))
            })
            .when_some(window_chrome::preference_hint(native_title_bar, custom_title_bar), |this, hint| {
                this.child(ui::hint_text(hint))
            })
            .when_some(status, |this, status| this.child(ui::hint_text(status)));

        ui::card()
            .bg(linear_gradient(
                115.,
                linear_color_stop(theme::mix(card(), 0.91, primary()), 0.),
                linear_color_stop(card(), 0.65),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(32.))
                    .child(details)
                    .child(div().flex_1().min_w(px(320.)).child(channel_preview(&shown, false, glass))),
            )
            .when_some(error, |this, error| this.child(ui::form_error(error)))
    }

    fn editor_card(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(editor) = &self.theme_editor else { return div() };
        let draft = editor.draft.clone();
        let hex = editor.hex.clone();
        let editing_id = editor.editing_id.clone();
        let glass = self.appearance.glassmorphism;
        let error = match &self.appearance_status {
            Some(Status::Error(message)) => Some(message.clone()),
            _ => None,
        };

        let scheme = segmented([(t("settings.appearance.filters.dark"), draft.dark), (t("settings.appearance.filters.light"), !draft.dark)].into_iter().enumerate().map(|(index, (label, pressed))| {
            segment(("theme-scheme", index), label, pressed)
                .flex_1()
                .on_click(cx.listener(move |this, _, _, cx| this.edit_draft(cx, |draft| draft.dark = index == 0)))
        }));
        let density = segmented(Density::ALL.into_iter().enumerate().map(|(index, density)| {
            segment(("theme-density", index), density.label(), draft.density == density)
                .flex_1()
                .on_click(cx.listener(move |this, _, _, cx| this.edit_draft(cx, |draft| draft.density = density)))
        }));

        let scheme = scheme.w_full();
        let density = density.w_full();
        let colors: Vec<AnyElement> = COLOR_FIELDS
            .iter()
            .enumerate()
            .map(|(index, key)| {
                let label = t(&format!("appearance.colors.{key}"));
                let field = TextField::ThemeColor(index);
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_1()
                    .min_w(px(150.))
                    .child(
                        div()
                            .id(("theme-swatch", index))
                            .flex_none()
                            .size(px(32.))
                            .rounded(radius_md())
                            .border_1()
                            .border_color(input())
                            .bg(swatch(draft.colors[index]))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    this.active_field = Some(field);
                                    window.focus(&this.focus, cx);
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(div().text_size(text_small()).child(label))
                            .child(self.text_field(field, ("theme-hex", index), &hex[index], cx).h(px(28.))),
                    )
                    .into_any_element()
            })
            .collect();

        let fields = div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .flex_1()
            .min_w(px(300.))
            .child(ui::field(t("settings.appearance.themeName"), self.text_field(TextField::ThemeName, "theme-name", &draft.name, cx)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(12.))
                    .gap_y(px(16.))
                    .child(option(150.).child(ui::field(t("settings.appearance.colorScheme"), scheme)))
                    .child(option(290.).child(ui::field(t("settings.appearance.densityLabel"), density)))
                    .child(option(150.).child(self.slider_control(SliderKind::ThemeRadius, t("settings.appearance.cornerRadius"), cx)))
                    .child(option(150.).child(self.slider_control(SliderKind::ThemeTextSize, t("settings.appearance.textSize"), cx))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(t("settings.appearance.colors")))
                    .child(div().flex().flex_wrap().gap(px(10.)).children(colors)),
            );

        let preview = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .flex_1()
            .min_w(px(300.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(t("settings.appearance.livePreview")))
            .child(channel_preview(&draft, true, glass))
            .child(ui::checkbox("preview-in-app", t("settings.appearance.previewInApp"), self.preview_in_app).on_click(cx.listener(|this, _, _, cx| {
                this.preview_in_app = !this.preview_in_app;
                cx.notify();
            })))
            .when(readability(&draft) < MIN_CONTRAST, |this| {
                this.child(ui::form_error(t("settings.appearance.lowContrast")))
            });

        let footer = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .pt(px(12.))
            .border_t_1()
            .border_color(border())
            .when(editing_id.is_some(), |this| {
                this.child(
                    ui::button_with("theme-delete", Variant::Destructive, None, t("settings.appearance.deleteTheme"))
                        .on_click(cx.listener(|this, _, _, cx| this.open_modal(Modal::DeleteTheme, cx))),
                )
            })
            .child(div().flex_1())
            .child(ui::button_with("theme-cancel", Variant::Outline, None, t("common.cancel")).on_click(cx.listener(|this, _, _, cx| this.close_editor(cx))))
            .child(ui::button_with("theme-save", Variant::Default, None, t("settings.appearance.saveTheme")).on_click(cx.listener(|this, _, _, cx| this.save_theme(cx))));

        ui::card()
            .child(ui::card_title(if editing_id.is_some() { t("settings.appearance.editTheme") } else { t("settings.appearance.createCustom") }))
            .child(div().flex().flex_wrap().items_start().gap(px(18.)).child(fields).child(preview))
            .when_some(error, |this, error| this.child(ui::form_error(error)))
            .child(footer)
    }

    fn built_in_gallery(&mut self, cx: &mut Context<Self>) -> Div {
        let filter = self.theme_filter;
        let themes: Vec<Theme> = match filter {
            ThemeFilter::All => built_in().to_vec(),
            ThemeFilter::Dark => built_in().iter().filter(|theme| theme.dark).cloned().collect(),
            ThemeFilter::Light => built_in().iter().filter(|theme| !theme.dark).cloned().collect(),
            ThemeFilter::Playful => PLAYFUL.iter().filter_map(|id| built_in_by_id(id)).cloned().collect(),
        };
        let filters = [
            (ThemeFilter::All, t("settings.appearance.filters.all")),
            (ThemeFilter::Dark, t("settings.appearance.filters.dark")),
            (ThemeFilter::Light, t("settings.appearance.filters.light")),
            (ThemeFilter::Playful, t("settings.appearance.filters.playful")),
        ];
        let tiles: Vec<AnyElement> = themes.into_iter().map(|theme| self.theme_tile(theme, cx).into_any_element()).collect();

        ui::card()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(ui::card_title(t("settings.appearance.builtIn")))
                    .child(segmented(filters.into_iter().enumerate().map(|(index, (value, label))| {
                        segment(("theme-filter", index), label, filter == value).on_click(cx.listener(move |this, _, _, cx| {
                            this.theme_filter = value;
                            cx.notify();
                        }))
                    }))),
            )
            .child(div().flex().flex_wrap().gap(px(12.)).children(tiles))
    }

    /// A gallery tile: a miniature of the app in the theme's colours, its name and its swatches.
    fn theme_tile(&mut self, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = self.appearance.is_selected(&theme.id, self.system_dark);
        let colors = theme.colors;
        let name = theme.name.clone();
        div()
            .id(ElementId::Name(format!("theme-{}", theme.id).into()))
            .flex()
            .flex_col()
            .w(px(150.))
            .p(px(6.))
            .rounded(radius_lg())
            .border_1()
            .border_color(if selected { primary() } else { border() })
            .bg(card())
            .cursor_pointer()
            .hover(|style| style.bg(control_hover()).border_color(if selected { primary() } else { input() }))
            .on_click(cx.listener(move |this, _, _, cx| this.select_theme(theme.clone(), cx)))
            .child(tile_preview(&colors, radius_lg().into()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.))
                    .min_h(px(36.))
                    .px(px(3.))
                    .child(div().min_w_0().text_size(text_small()).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.25)).child(name))
                    .when(selected, |this| {
                        this.child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size(px(18.))
                                .rounded_full()
                                .bg(primary())
                                .child(ui::icon("check", 13., primary_foreground())),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap(px(2.))
                    .mx(px(3.))
                    .mb(px(4.))
                    .h(px(6.))
                    .rounded(px(4.))
                    .overflow_hidden()
                    .children(SWATCHES.iter().map(|&index| div().flex_1().h_full().bg(swatch(colors[index])))),
            )
    }
}

/// One editor option: shares the row when there's room, takes the whole row otherwise.
fn option(min_width: f32) -> Div {
    div().flex_1().min_w(px(min_width))
}

fn with_hash(hex: &str) -> String {
    if hex.starts_with('#') { hex.to_string() } else { format!("#{hex}") }
}

/// The lowest contrast between either text colour and any surface it's drawn on.
fn readability(theme: &Theme) -> f32 {
    let c = &theme.colors;
    [color::TEXT, color::MUTED_TEXT]
        .iter()
        .flat_map(|&text| [color::BACKGROUND, color::PANEL, color::SURFACE].map(|base| contrast(c[text], c[base])))
        .fold(f32::INFINITY, f32::min)
}

/// `~/Downloads` when it exists, otherwise the home directory.
fn default_export_directory() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

/// A row of pressable buttons in a muted well (`.theme-filters`).
fn segmented(segments: impl Iterator<Item = Stateful<Div>>) -> Div {
    div()
        .flex()
        .flex_none()
        .gap(px(3.))
        .p(px(3.))
        .rounded(radius_lg())
        .border_1()
        .border_color(border())
        .bg(muted())
        .children(segments)
}

fn segment(id: impl Into<ElementId>, label: impl Into<SharedString>, pressed: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(30.))
        .px(px(10.))
        .rounded(radius_md())
        .border_1()
        .border_color(if pressed { primary() } else { gpui::transparent_black() })
        .when(pressed, |this| this.bg(control_selected()))
        .text_size(text_small())
        .font_weight(FontWeight::MEDIUM)
        .text_color(if pressed { foreground() } else { muted_foreground() })
        .cursor_pointer()
        .hover(|style| style.bg(control_hover()).text_color(foreground()))
        .child(label.into())
}

/// `.tile-preview`: a tiny window with a sidebar and a channel, drawn in the theme's own colours.
fn tile_preview(colors: &[u32; 14], app_radius: f32) -> Div {
    let c = |index: usize| swatch(colors[index]);
    let radius = px(app_radius.min(8.));
    let bar = |color: Hsla, height: f32| div().h(px(height)).rounded(px(2.)).bg(color);
    div()
        .flex()
        .flex_col()
        .justify_end()
        .w_full()
        .h(px(84.))
        .pt(px(10.))
        .px(px(10.))
        .rounded(radius)
        .border_1()
        .border_color(border())
        .overflow_hidden()
        .bg(theme::mix(c(color::BACKGROUND), 0.85, c(color::PRIMARY)))
        .child(
            div()
                .flex()
                .h(px(66.))
                .border_t_1()
                .border_l_1()
                .border_r_1()
                .border_color(c(color::BORDER))
                .rounded_t(radius)
                .overflow_hidden()
                .bg(c(color::BACKGROUND))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .w(relative(0.3))
                        .py(px(7.))
                        .px(px(5.))
                        .border_r_1()
                        .border_color(c(color::BORDER))
                        .bg(c(color::PANEL))
                        .child(bar(c(color::INPUT), 4.))
                        .child(bar(c(color::ACCENT), 8.))
                        .child(bar(c(color::INPUT), 4.).w(relative(0.74))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .gap(px(5.))
                        .py(px(7.))
                        .px(px(6.))
                        .child(bar(c(color::TEXT), 4.).w(relative(0.56)))
                        .child(bar(c(color::SURFACE), 10.).w(relative(0.85)))
                        .child(div().flex_1())
                        .child(bar(c(color::PRIMARY), 4.).w(relative(0.37))),
                ),
        )
}

/// `.sample`: the channel list, a message and the composer in `theme`'s colours, corner radius,
/// density and text size. Used for the current theme and the editor's live preview.
fn channel_preview(theme: &Theme, statuses: bool, glass: bool) -> Div {
    let c = |index: usize| swatch(theme.colors[index]);
    let scale = theme.text_size as f32 / 100.;
    let size = |base: f32| px(base * scale);
    let radius = theme.radius as f32;
    let gap = match theme.density {
        Density::Compact => 10.,
        Density::Comfortable => 14.,
        Density::Spacious => 18.,
    } * 0.7;
    let panel = if glass { c(color::PANEL).opacity(0.7) } else { c(color::PANEL) };
    let selected = theme::mix(c(color::PRIMARY), 0.14, c(color::PANEL));
    let header = || {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(size(48.))
            .px(px(gap))
            .py(px(7.))
            .border_b_1()
            .border_color(c(color::BORDER))
    };
    let row = |label: &str, active: bool| {
        div()
            .relative()
            .flex()
            .items_center()
            .min_h(size(32.))
            .pl(px(20.))
            .pr(px(8.))
            .rounded(px(radius * 0.8))
            .border_1()
            .border_color(if active { c(color::PRIMARY) } else { c(color::BORDER) })
            .overflow_hidden()
            .when(active, |this| {
                this.bg(selected)
                    .font_weight(FontWeight::BOLD)
                    .child(div().absolute().left_0().top_0().bottom_0().w(ACCENT_BAR).bg(c(color::PRIMARY)))
            })
            .child(div().truncate().child(label.to_string()))
    };

    let sidebar = div()
        .flex()
        .flex_col()
        .w(relative(0.29))
        .min_w_0()
        .border_r_1()
        .border_color(c(color::BORDER))
        .bg(panel)
        .child(header().child(div().font_weight(FontWeight::BOLD).text_size(size(14.)).child("Korero")))
        .child(div().flex().flex_col().gap(px(5.)).p(px(8.)).child(row(t("settings.appearance.sampleGeneral"), true)).child(row(t("settings.appearance.sampleLounge"), false)));

    let message = div()
        .flex()
        .items_start()
        .gap(px(8.))
        .px(px(gap))
        .py(px(5.))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(size(26.))
                .rounded_full()
                .bg(c(color::PRIMARY))
                .text_color(swatch(on_color(theme.colors[color::PRIMARY])))
                .font_weight(FontWeight::BOLD)
                .text_size(size(12.))
                .child("M"),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(6.))
                        .child(div().font_weight(FontWeight::BOLD).child("Moana"))
                        .child(div().text_size(size(10.)).text_color(c(color::MUTED_TEXT)).child("10:42 am")),
                )
                .child(t("settings.appearance.sampleMessage")),
        );

    let status_row = div().flex().flex_wrap().gap(px(5.)).px(px(gap)).children(STATUSES.iter().map(|&(index, key)| {
        let label = t(key);
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(7.))
            .py(px(2.))
            .rounded(px(radius * 0.6))
            .border_1()
            .border_color(c(index).opacity(0.45))
            .bg(c(index).opacity(0.12))
            .text_size(size(11.))
            .child(div().size(px(7.)).rounded_full().bg(c(index)))
            .child(label)
    }));

    let composer = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .p(px(gap * 0.8))
        .border_t_1()
        .border_color(c(color::BORDER))
        .child(
            div()
                .flex()
                .items_center()
                .flex_1()
                .min_w_0()
                .h(size(32.))
                .px(px(10.))
                .rounded(px(radius))
                .border_1()
                .border_color(c(color::INPUT))
                .text_color(c(color::MUTED_TEXT))
                .child(div().truncate().child(t("settings.appearance.sampleComposer"))),
        )
        .child(ui::icon("smile", 15., c(color::MUTED_TEXT)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(size(30.))
                .rounded(px(radius * 0.8))
                .bg(c(color::PRIMARY))
                .child(ui::icon("send", 15., swatch(on_color(theme.colors[color::PRIMARY])))),
        );

    let channel = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(
            header()
                .when(glass, |this| this.bg(c(color::SURFACE).opacity(0.55)))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(size(30.))
                        .rounded(px(radius * 0.8))
                        .border_1()
                        .border_color(c(color::BORDER))
                        .bg(c(color::SURFACE))
                        .child(ui::icon("message-circle", 15., c(color::TEXT))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(div().text_size(size(10.)).text_color(c(color::MUTED_TEXT)).child(t("settings.appearance.sampleChannelChat")))
                        .child(div().font_weight(FontWeight::BOLD).text_size(size(14.)).child(t("settings.appearance.sampleGeneral"))),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .gap(px(6.))
                .py(px(5.))
                .child(message)
                .when(statuses, |this| this.child(status_row)),
        )
        .child(composer);

    div()
        .flex()
        .w_full()
        .min_h(px(if statuses { 230. } else { 200. }))
        .rounded(px(radius * 1.4))
        .border_1()
        .border_color(c(color::BORDER))
        .overflow_hidden()
        .bg(c(color::BACKGROUND))
        .text_color(c(color::TEXT))
        .text_size(size(12.5))
        .line_height(relative(1.35))
        .child(sidebar)
        .child(channel)
}
