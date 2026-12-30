//! Emoji drawn from Twemoji (`twemoji-assets`).
//!
//! GPUI's Linux text system can't draw the COLRv1 emoji font that current distributions ship,
//! and a font without Latin glyphs can't be registered as a fallback. So emoji are never left to
//! the text system: text is split into runs of plain text and emoji, and each emoji is drawn as
//! its Twemoji image.
//!
//! The 72px PNGs are compiled into the binary. Each is decoded once, on first use, straight into a
//! GPUI `RenderImage`, so it draws in the same frame with no asset loading or decoding task.

use crate::i18n::t;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use gpui::{div, img, prelude::*, px, AnyElement, RenderImage, SharedString};
use twemoji_assets::png::PngTwemojiAsset;
use unicode_segmentation::UnicodeSegmentation;

/// The Twemoji PNG for one grapheme. Twemoji names most files without variation selector 16, but
/// keeps it inside some ZWJ sequences, so try the cluster as written and then without it.
fn asset(cluster: &str) -> Option<&'static PngTwemojiAsset> {
    // Plain ASCII is never an emoji: `#`, `*` and digits are only emoji in their keycap forms.
    if cluster.is_ascii() {
        return None;
    }
    PngTwemojiAsset::from_emoji(cluster).or_else(|| {
        let stripped: String = cluster.chars().filter(|c| *c != '\u{fe0f}').collect();
        (stripped != cluster).then(|| PngTwemojiAsset::from_emoji(&stripped)).flatten()
    })
}

/// Whether `cluster` (one grapheme) is an emoji Twemoji draws.
pub fn is_emoji(cluster: &str) -> bool {
    asset(cluster).is_some()
}

/// The decoded image for an asset, cached for the life of the process.
fn render_image(asset: &'static PngTwemojiAsset) -> Option<Arc<RenderImage>> {
    static CACHE: OnceLock<Mutex<HashMap<usize, Option<Arc<RenderImage>>>>> = OnceLock::new();
    let bytes: &'static [u8] = asset;
    let key = bytes.as_ptr() as usize;
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    cache
        .entry(key)
        .or_insert_with(|| {
            let mut pixels = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.into_rgba8();
            // GPUI wants BGRA.
            for pixel in pixels.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
            Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
        })
        .clone()
}

/// A run of text or a single emoji.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment<'a> {
    Text(&'a str),
    Emoji(&'a str),
}

/// Splits text into runs of plain text and individual emoji, using `is_emoji` to classify graphemes.
pub fn segments_with<'a>(text: &'a str, is_emoji: impl Fn(&str) -> bool) -> Vec<Segment<'a>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (index, cluster) in text.grapheme_indices(true) {
        if is_emoji(cluster) {
            if start < index {
                out.push(Segment::Text(&text[start..index]));
            }
            out.push(Segment::Emoji(cluster));
            start = index + cluster.len();
        }
    }
    if start < text.len() {
        out.push(Segment::Text(&text[start..]));
    }
    out
}

/// Splits text into runs of plain text and Twemoji emoji.
pub fn segments(text: &str) -> Vec<Segment<'_>> {
    segments_with(text, is_emoji)
}

/// Whether the text contains any emoji Twemoji draws.
pub fn contains_emoji(text: &str) -> bool {
    !text.is_ascii() && text.graphemes(true).any(is_emoji)
}

/// The decoded Twemoji image for one emoji grapheme.
pub fn render_image_for(cluster: &str) -> Option<Arc<RenderImage>> {
    asset(cluster).and_then(render_image)
}

/// One emoji drawn at `size` pixels. Anything Twemoji doesn't have falls back to text.
pub fn image(cluster: &str, size: f32) -> AnyElement {
    match asset(cluster).and_then(render_image) {
        Some(image) => img(image).size(px(size)).flex_none().into_any_element(),
        None => div().text_size(px(size)).line_height(px(size)).child(SharedString::from(cluster.to_string())).into_any_element(),
    }
}

/// Text with its emoji drawn as images, laid out inline (wrapping between words).
pub fn rich_text(text: &str, emoji_size: f32) -> AnyElement {
    if !contains_emoji(text) {
        return div().child(SharedString::from(text.to_string())).into_any_element();
    }
    let mut row = div().flex().flex_row().flex_wrap().items_center();
    for segment in segments(text) {
        match segment {
            Segment::Emoji(cluster) => row = row.child(div().mx(px(1.)).child(image(cluster, emoji_size))),
            // Words become separate children so the row can wrap between them.
            Segment::Text(run) => {
                for word in run.split_word_bounds() {
                    row = row.child(SharedString::from(word.to_string()));
                }
            }
        }
    }
    row.into_any_element()
}

/// Emoji per row in the picker grid.
pub const PICKER_COLUMNS: usize = 8;

/// Every emoji the picker offers, in Unicode order and default skin tone, limited to those
/// Twemoji draws.
pub fn catalog() -> &'static [&'static emojis::Emoji] {
    static CATALOG: OnceLock<Vec<&'static emojis::Emoji>> = OnceLock::new();
    CATALOG.get_or_init(|| emojis::iter().filter(|emoji| is_emoji(emoji.as_str())).collect())
}

/// One row of the picker grid.
#[derive(Clone, Debug)]
pub enum PickerRow {
    /// A category heading, shown when not searching.
    Header(emojis::Group),
    Emoji(Vec<&'static emojis::Emoji>),
}

pub fn group_label(group: emojis::Group) -> &'static str {
    match group {
        emojis::Group::SmileysAndEmotion => t("native.emoji.smileysEmotion"),
        emojis::Group::PeopleAndBody => t("native.emoji.peopleBody"),
        emojis::Group::AnimalsAndNature => t("native.emoji.animalsNature"),
        emojis::Group::FoodAndDrink => t("native.emoji.foodDrink"),
        emojis::Group::TravelAndPlaces => t("native.emoji.travelPlaces"),
        emojis::Group::Activities => t("native.emoji.activities"),
        emojis::Group::Objects => t("native.emoji.objects"),
        emojis::Group::Symbols => t("native.emoji.symbols"),
        emojis::Group::Flags => t("native.emoji.flags"),
    }
}

/// The picker grid: every group under its heading, or with `query`, the emoji whose name or
/// shortcode contains it.
pub fn picker_rows(query: &str) -> Vec<PickerRow> {
    let query = query.trim().to_lowercase();
    let mut rows = Vec::new();
    if query.is_empty() {
        for group in emojis::Group::iter() {
            rows.push(PickerRow::Header(group));
            let members: Vec<_> = catalog().iter().copied().filter(|emoji| emoji.group() == group).collect();
            rows.extend(members.chunks(PICKER_COLUMNS).map(|chunk| PickerRow::Emoji(chunk.to_vec())));
        }
    } else {
        let matches: Vec<_> = catalog().iter().copied().filter(|emoji| {
            emoji.name().to_lowercase().contains(&query) || emoji.shortcodes().any(|code| code.contains(query.as_str()))
        }).collect();
        rows.extend(matches.chunks(PICKER_COLUMNS).map(|chunk| PickerRow::Emoji(chunk.to_vec())));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_twemoji_with_and_without_variation_selectors() {
        for emoji in ["👍", "❤️", "❤", "👍🏽", "🛡️", "🏳️‍🌈", "#️⃣"] {
            assert!(is_emoji(emoji), "{emoji:?}");
        }
        for text in ["a", "1", "#", "é"] {
            assert!(!is_emoji(text), "{text:?}");
        }
    }

    #[test]
    fn decodes_to_an_image() {
        let image = render_image(asset("🎉").unwrap()).unwrap();
        assert_eq!(image.size(0).width.0, 72);
    }

    #[test]
    fn splits_text_and_emoji() {
        assert_eq!(
            segments("hi 👍🏽 there❤️"),
            vec![Segment::Text("hi "), Segment::Emoji("👍🏽"), Segment::Text(" there"), Segment::Emoji("❤️")]
        );
        assert_eq!(segments("plain"), vec![Segment::Text("plain")]);
    }

    #[test]
    fn catalog_rows_start_each_group_with_a_header() {
        let rows = picker_rows("");
        let headers: Vec<_> = rows.iter().filter_map(|row| match row { PickerRow::Header(group) => Some(*group), _ => None }).collect();
        assert_eq!(headers.len(), emojis::Group::iter().count());
        assert!(matches!(rows[0], PickerRow::Header(emojis::Group::SmileysAndEmotion)));
        assert!(rows.iter().all(|row| match row { PickerRow::Emoji(list) => (1..=PICKER_COLUMNS).contains(&list.len()), _ => true }));
    }

    #[test]
    fn catalog_only_holds_twemoji() {
        assert!(catalog().iter().all(|emoji| is_emoji(emoji.as_str())));
    }

    #[test]
    fn search_matches_names_and_shortcodes() {
        let found = |query| picker_rows(query).into_iter().flat_map(|row| match row { PickerRow::Emoji(list) => list, _ => Vec::new() })
            .map(|emoji| emoji.as_str()).collect::<Vec<_>>();
        assert!(found("thumbs").contains(&"👍"));
        assert!(found("TADA").contains(&"🎉"));
        assert!(found("zzzznothing").is_empty());
        assert!(picker_rows("heart").iter().all(|row| !matches!(row, PickerRow::Header(_))));
    }
}
