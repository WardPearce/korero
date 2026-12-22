//! Stickers (`StickerPicker.svelte`, `StickerMessage.svelte`), server emojis in messages and
//! reactions, `@mention` suggestions, the timestamp picker (`TimestampPicker.svelte`), voice memos
//! (`VoiceMemoButton.svelte`) and link embeds (`components/chat/embeds`).

use crate::i18n::{t, t_with};
use std::sync::Arc;

use chrono::{Datelike, Duration as Days, NaiveDate};
use gpui::{div, img, prelude::*, px, relative, AnyElement, Context, Div, FontWeight, MouseButton, ObjectFit, RenderImage, SharedString};
use korero_client::administration::EmojiKind;
use korero_client::chat::{LinkPreview, LinkPreviewPost};
use korero_client::Origin;

use crate::app::KoreroApp;
use crate::components::{Button, IconButton, Popover, Select, Side, Tooltip};
use crate::rich_text::timestamps;
use crate::state::custom_emoji;
use crate::theme::{self, *};
use crate::ui;

/// Links shown as embeds below one message; more are left as plain links.
pub(super) const MAX_EMBEDS: usize = 3;
const EMBED_WIDTH: f32 = 448.;
const STICKER_SIZE: f32 = 200.;

impl KoreroApp {
    /// A sticker in a message: its image, or a note when it was deleted.
    pub(super) fn sticker_message(&mut self, sticker_id: &str, cx: &mut Context<Self>) -> AnyElement {
        let name = self.custom_emoji(sticker_id).filter(|item| item.kind == EmojiKind::Sticker).map(|item| item.name.clone());
        let image = self.custom_emoji_image(sticker_id, cx);
        match (image, name) {
            (Some(image), name) => div().id(SharedString::from(format!("sticker-{sticker_id}"))).mt(px(2.))
                .when_some(name, |sticker, name| sticker.tooltip(Tooltip::text(name)))
                .child(fitted(&image, STICKER_SIZE, STICKER_SIZE))
                .into_any_element(),
            (None, _) if custom_emoji::failed(sticker_id) || self.custom_emojis_listed() && self.custom_emoji(sticker_id).is_none() => {
                div().italic().text_color(muted_foreground()).child(t("native.chat.compose.thisStickerWasDeleted")).into_any_element()
            }
            (None, _) => div().size(px(STICKER_SIZE)).rounded(radius_md()).bg(theme::muted().opacity(0.4)).into_any_element(),
        }
    }

    fn custom_emojis_listed(&self) -> bool {
        self.focused_live().is_some_and(|server| server.emojis.items.is_some())
    }

    /// Asks for the images of the server emojis and stickers in `ids`.
    pub(super) fn load_custom_images<'a>(&mut self, ids: impl IntoIterator<Item = &'a str>, cx: &mut Context<Self>) {
        for id in ids {
            if custom_emoji::image(id).is_none() {
                self.load_custom_emoji(id, cx);
            }
        }
    }

    /// The sticker picker's button and popover.
    pub(super) fn sticker_picker(&self, disabled: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.chat.compose.sticker_picker && !disabled;
        let app = cx.weak_entity();
        Popover::new("composer-sticker-popover",
            IconButton::new("composer-sticker", "sticker").tooltip(t("chat.chooseSticker")).selected(open).disabled(disabled)
                .on_click(cx.listener(|app, _, _, cx| {
                    app.chat.compose.sticker_picker = !app.chat.compose.sticker_picker;
                    app.chat.emoji_picker = None;
                    app.chat.compose.timestamp = None;
                    let stickers: Vec<_> = app.custom_emojis_of(EmojiKind::Sticker).into_iter().map(|item| item.id).collect();
                    app.load_custom_images(stickers.iter().map(String::as_str), cx);
                    cx.notify();
                })))
            .side(Side::AboveEnd)
            .width(px(340.))
            .content(open.then(|| self.sticker_panel(cx)))
            .on_close(move |_, cx| {
                let _ = app.update(cx, |app, cx| {
                    app.chat.compose.sticker_picker = false;
                    cx.notify();
                });
            })
    }

    fn sticker_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let stickers = self.custom_emojis_of(EmojiKind::Sticker);
        if stickers.is_empty() {
            return div().p(space::LG).child(ui::hint_text(t("chat.noStickers")).text_center()).into_any_element();
        }
        div().id("sticker-grid").flex().flex_wrap().gap(px(2.)).p(space::SM).max_h(px(380.)).overflow_y_scroll()
            .children(stickers.into_iter().map(|sticker| {
                let id = sticker.id.clone();
                div().id(SharedString::from(format!("pick-sticker-{}", sticker.id))).flex().items_center().justify_center()
                    .size(px(76.)).rounded(radius_md()).cursor_pointer().hover(|style| style.bg(control_hover()))
                    .tooltip(Tooltip::text(sticker.name.clone()))
                    .child(match custom_emoji::image(&sticker.id) {
                        Some(image) => fitted(&image, 62., 62.).into_any_element(),
                        None => placeholder(40.).into_any_element(),
                    })
                    .on_click(cx.listener(move |app, _, _, cx| app.send_chat_sticker(id.clone(), cx)))
            }))
            .into_any_element()
    }

    /// The server's emojis at the top of the emoji picker, filtered by `query`.
    pub(super) fn custom_emoji_section(&self, query: &str, cx: &mut Context<Self>) -> Option<Div> {
        let needle = query.trim().trim_matches(':').to_lowercase();
        let emojis: Vec<_> = self.custom_emojis_of(EmojiKind::Emoji).into_iter()
            .filter(|emoji| needle.is_empty() || emoji.name.contains(&needle)).collect();
        if emojis.is_empty() {
            return None;
        }
        Some(div().flex().flex_col().gap(space::XXS).px(space::SM).pb(space::XS).border_b_1().border_color(border())
            .child(div().text_size(text_caption()).font_weight(FontWeight::SEMIBOLD).text_color(muted_foreground()).child(t("native.chat.compose.thisServer")))
            .child(div().id("custom-emoji-grid").flex().flex_wrap().max_h(px(112.)).overflow_y_scroll().children(emojis.into_iter().map(|emoji| {
                let picked = emoji.clone();
                div().id(SharedString::from(format!("custom-emoji-{}", emoji.id))).flex().flex_none().items_center().justify_center()
                    .size(px(36.)).rounded(radius_md()).cursor_pointer().hover(|style| style.bg(control_hover()))
                    .tooltip(Tooltip::text(format!(":{}:", emoji.name)))
                    .child(match custom_emoji::image(&emoji.id) {
                        Some(image) => fitted(&image, 24., 24.).into_any_element(),
                        None => placeholder(20.).into_any_element(),
                    })
                    .on_click(cx.listener(move |app, _, window, cx| app.pick_custom_emoji(picked.id.clone(), picked.name.clone(), window, cx)))
            }))))
    }

    /// A reaction's emoji: Twemoji, or a server emoji's image.
    pub(super) fn reaction_emoji(&self, emoji: &str, size: f32) -> AnyElement {
        match custom_emoji::custom_reaction(emoji) {
            Some(id) => match custom_emoji::image(id) {
                Some(image) => fitted(&image, size, size).into_any_element(),
                None => ui::icon("smile", size, muted_foreground()).into_any_element(),
            },
            None => ui::emoji(emoji, size),
        }
    }

    /// The reaction's name for its tooltip.
    pub(super) fn reaction_name(&self, emoji: &str) -> String {
        match custom_emoji::custom_reaction(emoji) {
            Some(id) => self.custom_emoji(id).map_or_else(|| t("native.chat.compose.serverEmoji").into(), |item| format!(":{}:", item.name)),
            None => emoji.to_owned(),
        }
    }

    /// `@mention` suggestions for the query before the caret, above the composer.
    pub(super) fn mention_suggestions(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (_, candidates) = self.chat_mention_candidates(cx)?;
        let active = self.chat.compose.mention_index.min(candidates.len() - 1);
        Some(div().flex().flex_col().p(space::XS).rounded(radius_lg()).border_1().border_color(border()).bg(theme::popover())
            .child(div().px(space::SM).py(space::XXS).text_size(text_caption()).text_color(muted_foreground())
                .child(t("native.chat.compose.mentionToChooseEnterOr")))
            .children(candidates.into_iter().enumerate().map(|(index, candidate)| {
                let role = candidate.kind == crate::rich_text::MentionKind::Role;
                div().id(("mention-candidate", index)).flex().items_center().gap(space::SM).px(space::SM).py(space::XS)
                    .rounded(radius_md()).cursor_pointer()
                    .when(index == active, |row| row.bg(control_selected()))
                    .hover(|style| style.bg(control_hover()))
                    .child(if role { ui::icon("users", 16., muted_foreground()).into_any_element() }
                        else { self.account_avatar(&candidate.label, Some(&candidate.target), 20., cx).into_any_element() })
                    .child(div().flex_1().truncate().child(candidate.label.clone()))
                    .when(role, |row| row.child(ui::hint_text(t("native.chat.compose.role")).text_size(text_caption())))
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.pick_chat_mention(index, cx);
                        app.focus_composer(window, cx);
                    }))
            })))
    }

    /// The timestamp picker's button and popover.
    pub(super) fn timestamp_picker(&self, disabled: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.chat.compose.timestamp.is_some() && !disabled;
        let app = cx.weak_entity();
        Popover::new("composer-timestamp-popover",
            IconButton::new("composer-timestamp", "calendar-clock").tooltip(t("native.chat.compose.insertTimestamp")).selected(open).disabled(disabled)
                .on_click(cx.listener(|app, _, _, cx| {
                    app.chat.emoji_picker = None;
                    app.chat.compose.sticker_picker = false;
                    app.toggle_timestamp_picker(cx);
                })))
            .side(Side::AboveEnd)
            .width(px(560.))
            .content(open.then(|| self.timestamp_panel(cx)))
            .on_close(move |_, cx| {
                let _ = app.update(cx, |app, cx| {
                    app.chat.compose.timestamp = None;
                    cx.notify();
                });
            })
    }

    fn timestamp_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(draft) = self.chat.compose.timestamp.clone() else { return div().into_any_element() };
        let twenty_four = self.prefs.clock.twenty_four();
        let seconds = draft.seconds();
        let month = draft.month;
        let first = month - Days::days(i64::from(month.weekday().num_days_from_sunday()));
        let mut grid = div().flex().flex_col().gap(px(2.));
        for week in 0..6 {
            let mut row = div().flex().gap(px(2.));
            for weekday in 0..7 {
                let day = first + Days::days(week * 7 + weekday);
                let selected = day == draft.date;
                let outside = day.month() != month.month();
                row = row.child(div().id(SharedString::from(format!("timestamp-day-{day}"))).flex().items_center().justify_center()
                    .size(px(30.)).rounded(radius_md()).text_size(text_small()).cursor_pointer()
                    .when(outside, |cell| cell.text_color(muted_foreground().opacity(0.6)))
                    .when(selected, |cell| cell.bg(primary()).text_color(primary_foreground()))
                    .when(!selected, |cell| cell.hover(|style| style.bg(control_hover())))
                    .child(day.day().to_string())
                    .on_click(cx.listener(move |app, _, _, cx| app.edit_timestamp(|draft| {
                        draft.date = day;
                        draft.month = day.with_day(1).unwrap_or(day);
                    }, cx))));
            }
            grid = grid.child(row);
        }
        let shift = |months: i32| move |draft: &mut crate::state::chat::compose::TimestampDraft| {
            let total = draft.month.year() * 12 + draft.month.month0() as i32 + months;
            if let Some(next) = NaiveDate::from_ymd_opt(total.div_euclid(12), total.rem_euclid(12) as u32 + 1, 1) {
                draft.month = next;
            }
        };
        let hours: Vec<String> = (0..24).map(|hour| if twenty_four { format!("{hour:02}") } else {
            format!("{} {}", if hour % 12 == 0 { 12 } else { hour % 12 }, if hour < 12 { "AM" } else { "PM" })
        }).collect();
        let minutes: Vec<String> = (0..60).map(|minute| format!("{minute:02}")).collect();
        let calendar = div().flex().flex_col().gap(space::SM)
            .child(div().flex().items_center().justify_between()
                .child(IconButton::new("timestamp-previous-month", "chevron-left").ghost().tooltip(t("native.chat.compose.previousMonth"))
                    .on_click(cx.listener(move |app, _, _, cx| app.edit_timestamp(shift(-1), cx))))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(month.format("%B %Y").to_string()))
                .child(IconButton::new("timestamp-next-month", "chevron-right").ghost().tooltip(t("native.chat.compose.nextMonth"))
                    .on_click(cx.listener(move |app, _, _, cx| app.edit_timestamp(shift(1), cx)))))
            .child(div().flex().gap(px(2.)).children([t("native.chat.compose.su"), t("native.chat.compose.mo"), t("native.chat.compose.tu"), t("native.chat.compose.we"), t("native.chat.compose.th"), t("native.chat.compose.fr"), t("native.chat.compose.sa")].into_iter().map(|label| {
                div().w(px(30.)).text_center().text_size(text_caption()).text_color(muted_foreground()).child(label)
            })))
            .child(grid)
            .child(div().flex().items_center().gap(space::SM)
                .child(Select::new("timestamp-hour", hours).selected(Some(draft.hour as usize)).w(px(92.))
                    .on_select(cx.listener(|app, hour: &usize, _, cx| app.edit_timestamp(|draft| draft.hour = *hour as u32, cx))))
                .child(div().child(":"))
                .child(Select::new("timestamp-minute", minutes).selected(Some(draft.minute as usize)).w(px(72.))
                    .on_select(cx.listener(|app, minute: &usize, _, cx| app.edit_timestamp(|draft| draft.minute = *minute as u32, cx))))
                .child(Button::new("timestamp-now").small().label(t("chat.timestamp.now")).on_click(cx.listener(|app, _, _, cx| app.reset_timestamp(cx)))));
        let styles = div().flex().flex_col().flex_1().min_w_0().gap(px(2.)).pl(space::MD).border_l_1().border_color(border())
            .children(timestamps::STYLES.into_iter().map(|(style, label)| {
                let shown = seconds.map_or_else(|| "—".to_owned(), |seconds| timestamps::format(seconds, style, draft.now, twenty_four));
                div().id(SharedString::from(format!("timestamp-style-{style}"))).px(space::SM).py(space::XS).rounded(radius_md())
                    .text_size(text_small()).truncate().cursor_pointer().hover(|row| row.bg(primary().opacity(0.16)))
                    .tooltip(Tooltip::text(t(label)))
                    .child(shown)
                    .on_click(cx.listener(move |app, _, window, cx| app.insert_timestamp(style, window, cx)))
            }));
        div().flex().gap(space::MD).p(space::SM).child(calendar).child(styles).into_any_element()
    }

    /// Hold to record a voice memo; letting go over the button sends it and elsewhere cancels it.
    pub(super) fn voice_memo_button(&self, disabled: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !cfg!(feature = "video") {
            return None;
        }
        let memo = &self.chat.compose.memo;
        let recording = memo.started.is_some();
        let disabled = disabled || memo.sending;
        // An outline icon button (`.icon-button`) that pulses red while held.
        let button = div().id("voice-memo").flex().flex_none().items_center().justify_center().size(control_height())
            .rounded(radius_lg()).border_1()
            .map(|button| if recording {
                button.border_color(theme::destructive())
            } else {
                button.border_color(theme::input()).bg(theme::field())
            })
            .when(!recording && !disabled, |button| button.cursor_pointer().hover(|style| style.bg(control_hover())))
            .when(disabled, |button| button.opacity(0.5))
            .when(!recording, |button| button.tooltip(Tooltip::text(t("chat.composer.voiceMemo"))))
            .child(ui::icon("mic", 17., if recording { theme::primary_foreground() } else { foreground() }))
            .when(!disabled, |button| button
                .on_mouse_down(MouseButton::Left, cx.listener(|app, _, _, cx| {
                    cx.stop_propagation();
                    app.start_voice_memo(cx);
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|app, _, _, cx| app.finish_voice_memo(false, cx)))
                .on_mouse_up_out(MouseButton::Left, cx.listener(|app, _, _, cx| app.finish_voice_memo(true, cx))));
        Some(if recording {
            super::composer::pulse("voice-memo-pulse", button, |button, level| button.bg(theme::destructive().opacity(0.45 + 0.55 * level)))
        } else {
            button.into_any_element()
        })
    }

    /// What happened to the last memo. The recording itself shows in the composer strip.
    pub(super) fn voice_memo_status(&self, cx: &mut Context<Self>) -> Option<Div> {
        let memo = &self.chat.compose.memo;
        if memo.sending {
            return Some(div().px(space::MD).child(ui::hint_text(t("native.chat.compose.sendingVoiceMemo")).text_size(text_small())));
        }
        memo.notice.clone().map(|notice| div().flex().items_center().gap(space::XS).rounded(radius_md()).bg(theme::card()).pl(space::MD)
            .child(div().flex_1().text_size(text_small()).text_color(muted_foreground()).child(notice))
            .child(IconButton::new("dismiss-memo-notice", "x").ghost().tooltip(t("native.chat.compose.dismiss"))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.chat.compose.memo.notice = None;
                    cx.notify();
                }))))
    }

    /// Link embeds under a message, or a button that loads them when previews load on request.
    pub(super) fn message_embeds(&mut self, origin: &Origin, message_id: &str, links: &[String], cx: &mut Context<Self>) -> Option<AnyElement> {
        if links.is_empty() {
            return None;
        }
        let automatic = self.checks.contains("chat.preview");
        if !automatic && !self.chat.compose.shown_previews.contains(message_id) {
            let id = message_id.to_owned();
            let label = if links.len() == 1 { t("chat.embed.showPreviews_one").to_owned() } else { t_with("chat.embed.showPreviews_other", &[("count", &links.len())]) };
            return Some(Button::new(SharedString::from(format!("show-previews-{message_id}"))).small().ghost().icon("image").label(label)
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.chat.compose.shown_previews.insert(id.clone());
                    cx.notify();
                }))
                .into_any_element());
        }
        let embeds: Vec<_> = links.iter().enumerate().filter_map(|(index, url)| self.link_embed(origin, message_id, index, url, cx)).collect();
        (!embeds.is_empty()).then(|| div().flex().flex_col().items_start().gap(space::SM).mt(space::XS).children(embeds).into_any_element())
    }

    fn link_embed(&mut self, origin: &Origin, message_id: &str, index: usize, url: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let key = SharedString::from(format!("embed-{message_id}-{index}"));
        if let Some((id, _)) = youtube_video(url) {
            let thumbnail = format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg");
            let poster = self.preview_image(origin, &thumbnail, cx).ok().flatten();
            return Some(self.video_card(key, poster, t("native.chat.compose.youtubeOpensInYourBrowser"), url, cx));
        }
        let direct = direct_media_kind(url);
        let preview = if direct.is_none() { self.link_preview(origin, url, cx) } else { None };
        let kind = direct.or_else(|| preview.as_ref().and_then(|preview| match preview.kind.as_str() {
            "image" => Some(MediaKind::Image),
            "video" => Some(MediaKind::Video),
            _ => None,
        }));
        let media_url = preview.as_ref().map_or_else(|| url.to_owned(), |preview| preview.url.clone());
        match kind {
            Some(MediaKind::Image) => {
                let image = self.preview_image(origin, &media_url, cx).ok()?;
                Some(self.image_embed(key, image, url, cx))
            }
            Some(MediaKind::Video) => Some(self.video_card(key, None, t("native.chat.compose.videoOpensInYourBrowser"), url, cx)),
            None => {
                let preview = preview?;
                match &preview.post {
                    Some(post) if preview.kind == "post" => Some(self.post_card(origin, key, post, url, cx)),
                    _ => Some(self.link_card(origin, key, &preview, url, cx)),
                }
            }
        }
    }

    fn image_embed(&self, key: SharedString, image: Option<Arc<RenderImage>>, url: &str, cx: &mut Context<Self>) -> AnyElement {
        let url = url.to_owned();
        let shown = image.clone();
        div().id(key).rounded(radius_md()).overflow_hidden().bg(theme::muted()).cursor_pointer()
            .child(match image {
                Some(image) => fitted(&image, 416., 320.).into_any_element(),
                None => div().w(px(240.)).h(px(140.)).into_any_element(),
            })
            .on_click(cx.listener(move |app, _, _, cx| match &shown {
                Some(image) => app.open_linked_image(image.clone(), &url, cx),
                None => cx.open_url(&url),
            }))
            .into_any_element()
    }

    fn video_card(&self, key: SharedString, poster: Option<Arc<RenderImage>>, hint: &str, url: &str, cx: &mut Context<Self>) -> AnyElement {
        let url = url.to_owned();
        let height = EMBED_WIDTH * 9. / 16.;
        div().id(key).relative().w(px(EMBED_WIDTH)).max_w(relative(1.)).h(px(height)).rounded(radius_md()).overflow_hidden()
            .bg(gpui::black()).cursor_pointer().flex().flex_col().items_center().justify_center().gap(space::SM)
            .when_some(poster, |card, poster| card.child(div().absolute().inset_0()
                .child(img(poster).size_full().object_fit(ObjectFit::Cover))))
            .child(div().relative().flex().items_center().justify_center().size(px(54.)).rounded_full()
                .bg(theme::background().opacity(0.8)).child(ui::icon("play", 22., primary())))
            .child(div().relative().px(space::SM).rounded(radius_sm()).bg(gpui::black().opacity(0.55)).text_size(text_small())
                .text_color(gpui::white()).child(hint.to_owned()))
            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url)))
            .into_any_element()
    }

    fn link_card(&mut self, origin: &Origin, key: SharedString, preview: &LinkPreview, url: &str, cx: &mut Context<Self>) -> AnyElement {
        let host = url::Url::parse(&preview.url).ok().and_then(|url| url.host_str().map(|host| host.trim_start_matches("www.").to_owned())).unwrap_or_default();
        let site = preview.site_name.clone().unwrap_or(host);
        let icon = preview.icon.as_deref().and_then(|icon| self.preview_image(origin, icon, cx).ok().flatten());
        let image = preview.image.as_deref().and_then(|image| self.preview_image(origin, image, cx).ok().flatten());
        let large = preview.large_image && image.is_some();
        let accent = preview.theme_color.as_deref().and_then(parse_color).unwrap_or_else(border);
        let published = preview.published_at.as_deref().and_then(published_seconds);
        let twenty_four = self.prefs.clock.twenty_four();
        let open = url.to_owned();
        let text = div().flex().flex_col().gap(px(3.)).flex_1().min_w_0()
            .child(div().flex().items_center().gap(space::XS).min_w_0().text_size(text_caption()).text_color(muted_foreground())
                .when_some(icon, |row, icon| row.child(fitted(&icon, 16., 16.)))
                .child(div().truncate().child(site.clone()))
                .when_some(preview.author.clone().filter(|author| *author != site), |row, author| row.child("·").child(div().truncate().child(author))))
            .when_some(preview.title.clone(), |text, title| text.child(div().id("link-title").font_weight(FontWeight::SEMIBOLD)
                .text_color(primary()).line_clamp(2).cursor_pointer().hover(|style| style.underline())
                .child(title).on_click(cx.listener(move |_, _, _, cx| cx.open_url(&open)))))
            .when_some(preview.description.clone(), |text, description| text.child(div().text_size(text_small())
                .text_color(foreground().opacity(0.8)).line_clamp(3).child(description)))
            .when_some(published, |text, seconds| text.child(div().text_size(text_caption()).text_color(muted_foreground())
                .child(timestamps::format(seconds, 'D', 0, twenty_four))));
        let card = div().id(key).flex().gap(space::MD).w(px(EMBED_WIDTH)).max_w(relative(1.)).px(space::MD).py(space::SM)
            .relative().overflow_hidden().rounded(radius_md()).border_1().border_color(border()).bg(theme::card());
        let card = if large { card.flex_col() } else { card.items_start() };
        card.child(text)
            .when_some(image, |card, image| card.child(if large {
                div().rounded(radius_md()).overflow_hidden().child(fitted(&image, EMBED_WIDTH - 28., 320.)).into_any_element()
            } else {
                div().flex_none().size(px(80.)).rounded(radius_sm()).overflow_hidden().bg(theme::muted())
                    .child(img(image).size_full().object_fit(ObjectFit::Cover)).into_any_element()
            }))
            .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(accent))
            .into_any_element()
    }

    fn post_card(&mut self, origin: &Origin, key: SharedString, post: &LinkPreviewPost, url: &str, cx: &mut Context<Self>) -> AnyElement {
        let avatar = post.author_avatar.as_deref().and_then(|avatar| self.preview_image(origin, avatar, cx).ok().flatten());
        let media: Vec<_> = post.media.iter().filter_map(|item| {
            let source = if item.kind == "image" { Some(item.url.as_str()) } else { item.thumbnail.as_deref() };
            let image = self.preview_image(origin, source?, cx).ok()?;
            Some((item.url.clone(), item.kind != "image", image))
        }).collect();
        let published = post.published_at.as_deref().and_then(published_seconds);
        let twenty_four = self.prefs.clock.twenty_four();
        let (open, quote) = (url.to_owned(), post.quote.as_ref().map(|quote| quote.url.clone()));
        let counts: Vec<_> = [("message-circle", post.replies, "replies"), ("repeat-2", post.reposts, "reposts"), ("heart", post.likes, "likes")]
            .into_iter().filter_map(|(icon, count, label)| count.map(|count| (icon, count, label))).collect();
        let grid = media.len() > 1;
        div().id(key).flex().flex_col().gap(space::SM).w(px(EMBED_WIDTH)).max_w(relative(1.)).px(space::MD).py(space::SM)
            .rounded(radius_md()).border_1().border_color(border()).bg(theme::card()).relative().overflow_hidden()
            .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(foreground()))
            .child(div().flex().items_center().gap(space::SM).min_w_0()
                .when_some(avatar, |row, avatar| row.child(div().flex_none().size(px(36.)).rounded_full().overflow_hidden()
                    .child(img(avatar).size_full().object_fit(ObjectFit::Cover))))
                .child(div().flex().flex_col().flex_1().min_w_0()
                    .child(div().id("post-author").truncate().font_weight(FontWeight::SEMIBOLD).cursor_pointer().hover(|style| style.underline())
                        .child(post.author_name.clone()).on_click(cx.listener(move |_, _, _, cx| cx.open_url(&open))))
                    .child(div().truncate().text_size(text_small()).text_color(muted_foreground()).child(format!("@{}", post.author_handle))))
                .child(div().text_color(muted_foreground()).child("𝕏")))
            .when(!post.text.is_empty(), |card| card.child(div().child(post.text.clone())))
            .when(!media.is_empty(), |card| card.child(div().flex().flex_wrap().gap(px(4.)).children(media.into_iter().enumerate().map(|(index, (link, video, image))| {
                let (width, height) = if grid { ((EMBED_WIDTH - 32.) / 2., 144.) } else { (EMBED_WIDTH - 28., 320.) };
                div().id(("post-media", index)).relative().rounded(radius_sm()).overflow_hidden().bg(theme::muted()).cursor_pointer()
                    .map(|cell| match image {
                        Some(image) if grid => cell.w(px(width)).h(px(height)).child(img(image).size_full().object_fit(ObjectFit::Cover)),
                        Some(image) => cell.child(fitted(&image, width, height)),
                        None => cell.w(px(width)).h(px(if grid { height } else { 180. })),
                    })
                    .when(video, |cell| cell.child(div().absolute().inset_0().flex().items_center().justify_center()
                        .child(div().flex().items_center().justify_center().size(px(44.)).rounded_full().bg(theme::background().opacity(0.8))
                            .child(ui::icon("play", 18., primary())))))
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&link)))
            }))))
            .when_some(post.quote.as_deref().zip(quote), |card, (quoted, link)| card.child(
                div().id("post-quote").flex().flex_col().gap(px(2.)).px(space::SM).py(space::XS).rounded(radius_sm())
                    .border_1().border_color(border()).cursor_pointer().hover(|style| style.bg(theme::muted()))
                    .child(div().flex().items_baseline().gap(space::XS).min_w_0()
                        .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(quoted.author_name.clone()))
                        .child(div().truncate().text_size(text_small()).text_color(muted_foreground()).child(format!("@{}", quoted.author_handle))))
                    .when(!quoted.text.is_empty(), |quote| quote.child(div().text_size(text_small()).line_clamp(4).child(quoted.text.clone())))
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&link))),
            ))
            .when(!counts.is_empty() || published.is_some(), |card| card.child(
                div().flex().flex_wrap().items_center().gap(space::MD).text_size(text_caption()).text_color(muted_foreground())
                    .children(counts.into_iter().map(|(icon, count, label)| div().id(SharedString::from(format!("post-{label}")))
                        .flex().items_center().gap(space::XS).tooltip(Tooltip::text(format!("{count} {label}")))
                        .child(ui::icon(icon, 14., muted_foreground())).child(compact_count(count))))
                    .child(div().flex_1())
                    .when_some(published, |row, seconds| row.child(timestamps::format(seconds, 'f', 0, twenty_four))),
            ))
            .into_any_element()
    }
}

impl KoreroApp {
    fn pick_custom_emoji(&mut self, id: String, name: String, window: &mut gpui::Window, cx: &mut Context<Self>) {
        use crate::state::chat::EmojiTarget;
        let Some(target) = self.chat.emoji_picker.clone() else { return };
        match target {
            EmojiTarget::Composer => {
                if let Some(room) = &self.chat.room {
                    let composer = room.composer.clone();
                    let atom = crate::rich_text::Atom::Emoji { id, name };
                    composer.update(cx, |composer, cx| composer.insert_atom(None, crate::rich_text::EMOJI_PLACEHOLDER, atom, "", cx));
                    self.focus_composer(window, cx);
                }
            }
            EmojiTarget::Reaction(message) => {
                let emoji = format!("custom:{id}");
                let Some(found) = self.chat.room.as_ref().and_then(|room| room.messages.iter().find(|item| item.id == message)) else { return };
                let reacted = !found.reactions.iter().any(|reaction| reaction.emoji == emoji && reaction.me);
                let payload = serde_json::json!({ "channelId": found.channel_id, "messageId": message, "emoji": emoji, "reacted": reacted });
                self.close_emoji_picker(cx);
                self.chat_action("message.react", payload, cx);
            }
            EmojiTarget::ChannelIcon => {}
        }
    }
}

/// An image scaled down to fit `width` by `height`, keeping its shape.
fn fitted(image: &Arc<RenderImage>, width: f32, height: f32) -> gpui::Img {
    let size = image.size(0);
    let (natural_width, natural_height) = ((size.width.0 as f32).max(1.), (size.height.0 as f32).max(1.));
    let scale = (width / natural_width).min(height / natural_height).min(1.);
    img(image.clone()).w(px(natural_width * scale)).h(px(natural_height * scale))
}

fn placeholder(size: f32) -> Div {
    div().size(px(size)).rounded(radius_sm()).bg(theme::muted().opacity(0.4))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MediaKind {
    Image,
    Video,
}

/// A `https` URL whose path names an image or video file (`directMediaKind`).
fn direct_media_kind(url: &str) -> Option<MediaKind> {
    let parsed = url::Url::parse(url).ok().filter(|url| url.scheme() == "https")?;
    let extension = parsed.path().rsplit_once('.')?.1.to_ascii_lowercase();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" => Some(MediaKind::Image),
        "mp4" | "m4v" | "webm" | "mov" | "ogv" => Some(MediaKind::Video),
        _ => None,
    }
}

/// The video ID and start time of a YouTube watch, share, Shorts, live or embed URL (`youtubeVideo`).
fn youtube_video(url: &str) -> Option<(String, u64)> {
    let parsed = url::Url::parse(url).ok().filter(|url| matches!(url.scheme(), "https" | "http"))?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let mut segments = parsed.path_segments()?;
    let id = if host == "youtu.be" {
        segments.next().map(str::to_owned)
    } else if ["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com", "youtube-nocookie.com", "www.youtube-nocookie.com"].contains(&host.as_str()) {
        match segments.next() {
            Some("watch") => parsed.query_pairs().find(|(key, _)| key == "v").map(|(_, value)| value.into_owned()),
            Some("shorts" | "live" | "embed" | "v") => segments.next().map(str::to_owned),
            _ => None,
        }
    } else {
        None
    }?;
    if id.len() != 11 || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-') {
        return None;
    }
    let time = parsed.query_pairs().find(|(key, _)| key == "t" || key == "start").map(|(_, value)| value.into_owned()).unwrap_or_default();
    Some((id, parse_start(&time)))
}

/// `1h2m3s`, `90s` or `90` as seconds; anything else is 0.
fn parse_start(time: &str) -> u64 {
    let mut total = 0;
    let mut number = String::new();
    for ch in time.chars() {
        match ch {
            '0'..='9' => number.push(ch),
            'h' | 'm' | 's' => {
                let value: u64 = number.parse().unwrap_or(0);
                total += value * match ch { 'h' => 3600, 'm' => 60, _ => 1 };
                number.clear();
            }
            _ => return 0,
        }
    }
    total + number.parse::<u64>().unwrap_or(0)
}

/// A `#rrggbb` theme color.
fn parse_color(value: &str) -> Option<gpui::Hsla> {
    let hex = value.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok().map(|rgb| gpui::rgb(rgb).into())
}

fn published_seconds(iso: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(iso).ok().map(|time| time.timestamp())
}

/// A count shortened as 1.2K and the like.
fn compact_count(value: u64) -> String {
    let short = |value: f64, unit: &str| {
        let rounded = (value * 10.).floor() / 10.;
        if rounded.fract() == 0. { format!("{rounded:.0}{unit}") } else { format!("{rounded:.1}{unit}") }
    };
    match value {
        0..=999 => value.to_string(),
        1_000..=999_999 => short(value as f64 / 1e3, "K"),
        1_000_000..=999_999_999 => short(value as f64 / 1e6, "M"),
        _ => short(value as f64 / 1e9, "B"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_youtube_links() {
        assert_eq!(youtube_video("https://youtu.be/dQw4w9WgXcQ?t=1m5s"), Some(("dQw4w9WgXcQ".into(), 65)));
        assert_eq!(youtube_video("https://www.youtube.com/watch?v=dQw4w9WgXcQ&start=30"), Some(("dQw4w9WgXcQ".into(), 30)));
        assert_eq!(youtube_video("https://www.youtube.com/shorts/dQw4w9WgXcQ"), Some(("dQw4w9WgXcQ".into(), 0)));
        assert_eq!(youtube_video("https://example.com/watch?v=dQw4w9WgXcQ"), None);
        assert_eq!(youtube_video("https://youtu.be/short"), None);
    }

    #[test]
    fn reads_media_links() {
        assert_eq!(direct_media_kind("https://x.test/a/cat.JPG"), Some(MediaKind::Image));
        assert_eq!(direct_media_kind("https://x.test/clip.webm"), Some(MediaKind::Video));
        assert_eq!(direct_media_kind("http://x.test/cat.png"), None);
        assert_eq!(direct_media_kind("https://x.test/page"), None);
    }

    #[test]
    fn shortens_counts() {
        assert_eq!(compact_count(999), "999");
        assert_eq!(compact_count(1_250), "1.2K");
        assert_eq!(compact_count(3_000_000), "3M");
    }
}
