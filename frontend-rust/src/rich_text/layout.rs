//! Lays out and paints a [`RichDoc`]: one wrapped line per block, inline marks as text runs,
//! block decorations (list markers, quote bars, code backgrounds) and Twemoji images.
//!
//! The editor and the read-only message view share it, so a draft looks the same as the message
//! it becomes.

use std::collections::BTreeSet;
use std::ops::Range;

use gpui::{
    fill, point, px, size, App, Bounds, Corners, Font, FontStyle, FontWeight, Hsla, Pixels, Point, SharedString, Size,
    StrikethroughStyle, TextAlign, TextRun, UnderlineStyle, Window, WrappedLine,
};
use unicode_segmentation::UnicodeSegmentation;

use super::doc::{Atom, BlockKind, Marks, RichDoc};
use crate::theme;

const LIST_INDENT: Pixels = px(24.);
const QUOTE_INDENT: Pixels = px(14.);
const QUOTE_BAR: Pixels = px(2.);
const CODE_PAD: Pixels = px(8.);
/// Above and below a code block, inside its background.
const CODE_PAD_Y: Pixels = px(6.);
/// Between blocks of different kinds, as `.rich-message > * + *` (`.35em`).
const BLOCK_GAP: f32 = 0.35;

/// Colors and fonts, read from the theme and the inherited text style when painting.
#[derive(Clone)]
pub struct Style {
    pub font: Font,
    pub mono: Font,
    pub font_size: Pixels,
    pub line_height: Pixels,
    pub color: Hsla,
    pub muted: Hsla,
    pub link: Hsla,
    pub code_background: Hsla,
    pub quote_bar: Hsla,
    /// Behind mentions and timestamps.
    pub chip: Hsla,
}

impl Style {
    pub fn from_window(window: &Window) -> Self {
        let text = window.text_style();
        let font = text.font();
        let mut mono = font.clone();
        mono.family = mono_family(window);
        Self {
            font,
            mono,
            font_size: text.font_size.to_pixels(window.rem_size()),
            line_height: window.line_height(),
            color: text.color,
            muted: theme::muted_foreground(),
            link: theme::primary(),
            code_background: theme::mix(theme::foreground(), 0.10, theme::field()),
            quote_bar: theme::border(),
            chip: theme::primary().opacity(0.16),
        }
    }
}

/// The first installed monospace family. GPUI doesn't resolve fontconfig's `monospace` alias.
fn mono_family(window: &Window) -> SharedString {
    static FAMILY: std::sync::OnceLock<SharedString> = std::sync::OnceLock::new();
    FAMILY.get_or_init(|| {
        const CANDIDATES: [&str; 9] = ["JetBrains Mono", "Noto Sans Mono", "DejaVu Sans Mono", "Liberation Mono", "Adwaita Mono",
            "SF Mono", "Menlo", "Consolas", "Courier New"];
        let installed = window.text_system().all_font_names();
        CANDIDATES.iter().find(|family| installed.iter().any(|name| name == *family))
            .map_or_else(|| SharedString::from(theme::MONO_FAMILY), |family| SharedString::from(*family))
    }).clone()
}

pub struct LaidLine {
    /// Byte range in the document, without the line break.
    pub range: Range<usize>,
    pub kind: BlockKind,
    /// The item number for ordered list lines.
    pub number: usize,
    /// Where the text starts, relative to the layout's origin.
    pub origin: Point<Pixels>,
    pub height: Pixels,
    pub shaped: WrappedLine,
    /// Emoji graphemes by byte range within the line, drawn as images over invisible glyphs.
    emoji: Vec<Range<usize>>,
    /// Server emojis among them, by the same ranges, with their IDs.
    custom: Vec<(Range<usize>, String)>,
}

/// A run of consecutive lines of one kind, drawn as one block: a code block's background or a
/// quote's bar spans all its lines.
struct Block {
    kind: BlockKind,
    top: Pixels,
    bottom: Pixels,
}

pub struct Layout {
    pub lines: Vec<LaidLine>,
    blocks: Vec<Block>,
    pub size: Size<Pixels>,
    pub width: Pixels,
    style: Style,
    /// Text shown in place of an empty document, in muted color.
    placeholder: bool,
}

/// Extra inputs to [`Layout::build`].
#[derive(Default)]
pub struct Decorations<'a> {
    pub links: &'a [(Range<usize>, String)],
    /// The IME composition, underlined.
    pub marked: Option<Range<usize>>,
    pub placeholder: Option<&'a str>,
}

impl Layout {
    pub fn build(doc: &RichDoc, decorations: Decorations, style: &Style, width: Pixels, window: &Window) -> Self {
        if doc.is_empty() {
            if let Some(placeholder) = decorations.placeholder.filter(|text| !text.is_empty()) {
                let placeholder = RichDoc::from_plain(&placeholder.replace('\n', " "));
                let mut muted = style.clone();
                muted.color = style.muted;
                let mut layout = Self::build(&placeholder, Decorations::default(), &muted, width, window);
                layout.placeholder = true;
                layout.style = style.clone();
                return layout;
            }
        }
        let mut lines = Vec::new();
        let mut blocks: Vec<Block> = Vec::new();
        let mut y = Pixels::ZERO;
        let mut number = 0;
        let gap = style.font_size * BLOCK_GAP;
        for line in doc.lines() {
            let previous = blocks.last().map(|block| block.kind);
            if previous != Some(line.kind) {
                if let Some(previous) = previous {
                    if previous == BlockKind::CodeBlock {
                        y += CODE_PAD_Y;
                    }
                    blocks.last_mut().expect("a previous block").bottom = y;
                    y += gap;
                }
                blocks.push(Block { kind: line.kind, top: y, bottom: y });
                if line.kind == BlockKind::CodeBlock {
                    y += CODE_PAD_Y;
                }
            }
            number = if line.kind == BlockKind::Ordered { number + 1 } else { 0 };
            let indent = indent(line.kind);
            let wrap = (width - indent - if line.kind == BlockKind::CodeBlock { CODE_PAD } else { Pixels::ZERO }).max(px(20.));
            let custom: Vec<(Range<usize>, String)> = doc.atoms().iter().filter_map(|(range, atom)| match atom {
                Atom::Emoji { id, .. } if line.range.start <= range.start && range.end <= line.range.end => {
                    Some((range.start - line.range.start..range.end - line.range.start, id.clone()))
                }
                _ => None,
            }).collect();
            let mut emoji: Vec<Range<usize>> = if line.text.is_ascii() {
                Vec::new()
            } else {
                line.text.grapheme_indices(true)
                    .filter(|(_, cluster)| crate::emoji::is_emoji(cluster))
                    .map(|(index, cluster)| index..index + cluster.len())
                    .collect()
            };
            for (range, _) in &custom {
                if !emoji.contains(range) {
                    emoji.push(range.clone());
                }
            }
            let runs = runs(doc, line.range.clone(), line.kind, &decorations, &emoji, style);
            let shaped = window.text_system()
                .shape_text(SharedString::from(line.text.to_owned()), style.font_size, &runs, Some(wrap), None)
                .ok()
                .and_then(|mut lines| (!lines.is_empty()).then(|| lines.remove(0)))
                .unwrap_or_default();
            let height = shaped.size(style.line_height).height.max(style.line_height);
            lines.push(LaidLine { range: line.range, kind: line.kind, number, origin: point(indent, y), height, shaped, emoji, custom });
            y += height;
        }
        if let Some(last) = blocks.last_mut() {
            if last.kind == BlockKind::CodeBlock {
                y += CODE_PAD_Y;
            }
            last.bottom = y;
        }
        Self { lines, blocks, size: size(width, y), width, style: style.clone(), placeholder: false }
    }

    fn line_for(&self, offset: usize) -> &LaidLine {
        self.lines.iter().find(|line| offset <= line.range.end).unwrap_or_else(|| self.lines.last().expect("a document has a line"))
    }

    /// The top-left of the caret at `offset`, relative to the layout's origin.
    pub fn position(&self, offset: usize) -> Point<Pixels> {
        if self.placeholder {
            return self.lines.first().map_or(Point::default(), |line| line.origin);
        }
        let line = self.line_for(offset);
        let local = offset.saturating_sub(line.range.start).min(line.range.len());
        line.origin + line.shaped.position_for_index(local, self.style.line_height).unwrap_or_default()
    }

    pub fn line_height(&self) -> Pixels {
        self.style.line_height
    }

    /// The document offset closest to `position`, relative to the layout's origin.
    pub fn index_at(&self, position: Point<Pixels>) -> usize {
        if self.placeholder {
            return 0;
        }
        let Some(first) = self.lines.first() else { return 0 };
        if position.y < first.origin.y {
            return 0;
        }
        // Between blocks, the nearer line.
        let distance = |line: &&LaidLine| if position.y < line.origin.y {
            line.origin.y - position.y
        } else {
            (position.y - (line.origin.y + line.height)).max(Pixels::ZERO)
        };
        let line = self.lines.iter().min_by(|a, b| distance(a).partial_cmp(&distance(b)).unwrap_or(std::cmp::Ordering::Equal))
            .expect("a document has a line");
        let local = position - line.origin;
        let local = point(local.x, local.y.clamp(Pixels::ZERO, line.height - px(1.)));
        let index = match line.shaped.closest_index_for_position(local, self.style.line_height) {
            Ok(index) | Err(index) => index,
        };
        line.range.start + index.min(line.range.len())
    }

    /// Rectangles covering `range`, relative to the layout's origin.
    pub fn selection_rects(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        let line_height = self.style.line_height;
        let mut rects = Vec::new();
        for line in &self.lines {
            if line.range.end < range.start || line.range.start > range.end || self.placeholder {
                continue;
            }
            let start = range.start.max(line.range.start) - line.range.start;
            let end = range.end.min(line.range.end) - line.range.start;
            let from = line.shaped.position_for_index(start, line_height).unwrap_or_default();
            let to = line.shaped.position_for_index(end, line_height).unwrap_or_default();
            // A selected line break shows as a little extra width.
            let trailing = if range.end > line.range.end { px(6.) } else { Pixels::ZERO };
            let right = self.width - line.origin.x;
            let mut y = from.y;
            while y <= to.y {
                let left = if y == from.y { from.x } else { Pixels::ZERO };
                let end_x = if y == to.y { to.x + trailing } else { right };
                if end_x > left {
                    rects.push(Bounds::from_corners(line.origin + point(left, y), line.origin + point(end_x, y + line_height)));
                }
                y += line_height;
            }
        }
        rects
    }

    /// The document offset of the character under `position`, if it is over one.
    pub fn offset_at(&self, position: Point<Pixels>) -> Option<usize> {
        if self.placeholder {
            return None;
        }
        let line = self.lines.iter().find(|line| position.y >= line.origin.y && position.y < line.origin.y + line.height)?;
        let index = line.shaped.index_for_position(position - line.origin, self.style.line_height).ok()?;
        Some(line.range.start + index)
    }

    /// The link under `position`, if any.
    pub fn link_at<'a>(&self, position: Point<Pixels>, links: &'a [(Range<usize>, String)]) -> Option<&'a str> {
        if links.is_empty() || self.placeholder {
            return None;
        }
        let line = self.lines.iter().find(|line| position.y >= line.origin.y && position.y < line.origin.y + line.height)?;
        let local = position - line.origin;
        let index = line.shaped.index_for_position(local, self.style.line_height).ok()?;
        let offset = line.range.start + index;
        links.iter().find(|(range, _)| range.contains(&offset)).map(|(_, url)| url.as_str())
    }

    /// Paints backgrounds, `selection`, text, emoji and block decorations at `origin`.
    pub fn paint(&self, origin: Point<Pixels>, selection: &[Bounds<Pixels>], selection_color: Hsla, window: &mut Window, cx: &mut App) {
        let style = &self.style;
        let line_height = style.line_height;
        for block in &self.blocks {
            let top = origin + point(Pixels::ZERO, block.top);
            let height = block.bottom - block.top;
            match block.kind {
                BlockKind::CodeBlock => window.paint_quad(fill(
                    Bounds::new(top, size(self.width, height)), style.code_background,
                ).corner_radii(px(4.))),
                BlockKind::Quote => window.paint_quad(fill(
                    Bounds::new(top, size(QUOTE_BAR, height)), style.quote_bar,
                ).corner_radii(px(1.))),
                _ => {}
            }
        }
        for rect in selection {
            window.paint_quad(fill(Bounds::new(origin + rect.origin, rect.size), selection_color));
        }
        for line in &self.lines {
            let text_origin = origin + line.origin;
            let _ = line.shaped.paint_background(text_origin, line_height, TextAlign::Left, None, window, cx);
            let _ = line.shaped.paint(text_origin, line_height, TextAlign::Left, None, window, cx);
            let marker = match line.kind {
                BlockKind::Bullet => Some("•".to_owned()),
                BlockKind::Ordered => Some(format!("{}.", line.number)),
                _ => None,
            };
            if let Some(marker) = marker {
                let color = if self.placeholder { style.muted } else { style.color };
                let run = TextRun { len: marker.len(), font: style.font.clone(), color, background_color: None, underline: None, strikethrough: None };
                let shaped = window.text_system().shape_line(marker.into(), style.font_size, &[run], None);
                let x = LIST_INDENT - px(6.) - shaped.width();
                let _ = shaped.paint(origin + point(x, line.origin.y), line_height, TextAlign::Left, None, window, cx);
            }
            let emoji_size = (style.font_size * 1.2).min(line_height);
            for range in &line.emoji {
                let custom = line.custom.iter().find(|(custom, _)| custom == range).map(|(_, id)| id.as_str());
                let image = match custom {
                    Some(id) => crate::state::custom_emoji::image(id),
                    None => crate::emoji::render_image_for(&line.shaped.text[range.clone()]),
                };
                let start = line.shaped.position_for_index(range.start, line_height).unwrap_or_default();
                let end = line.shaped.position_for_index(range.end, line_height).unwrap_or_default();
                let width = if end.y == start.y && end.x > start.x { end.x - start.x } else { emoji_size };
                let center = text_origin + start + point(width / 2., line_height / 2.);
                let bounds = Bounds::new(center - point(emoji_size / 2., emoji_size / 2.), size(emoji_size, emoji_size));
                match image {
                    Some(image) => { let _ = window.paint_image(bounds, bounds, Corners::default(), image, 0, false); }
                    // A server emoji still loading, or deleted: a faint placeholder.
                    None if custom.is_some() => window.paint_quad(fill(bounds, style.muted.opacity(0.25)).corner_radii(px(3.))),
                    None => {}
                }
            }
        }
    }
}

fn indent(kind: BlockKind) -> Pixels {
    match kind {
        BlockKind::Paragraph => Pixels::ZERO,
        BlockKind::Bullet | BlockKind::Ordered => LIST_INDENT,
        BlockKind::Quote => QUOTE_INDENT,
        BlockKind::CodeBlock => CODE_PAD,
    }
}

fn runs(doc: &RichDoc, range: Range<usize>, kind: BlockKind, decorations: &Decorations, emoji: &[Range<usize>], style: &Style) -> Vec<TextRun> {
    let mut breaks = BTreeSet::from([range.start, range.end]);
    let inside = |offset: usize| (range.start..=range.end).contains(&offset);
    for (run, _) in doc.runs(range.clone()) {
        breaks.insert(run.start);
    }
    for (link, _) in decorations.links {
        breaks.extend([link.start, link.end].into_iter().filter(|offset| inside(*offset)));
    }
    if let Some(marked) = &decorations.marked {
        breaks.extend([marked.start, marked.end].into_iter().filter(|offset| inside(*offset)));
    }
    for cluster in emoji {
        breaks.extend([range.start + cluster.start, range.start + cluster.end]);
    }
    for (atom, _) in doc.atoms() {
        breaks.extend([atom.start, atom.end].into_iter().filter(|offset| inside(*offset)));
    }
    let breaks: Vec<_> = breaks.into_iter().collect();
    breaks.windows(2).filter(|pair| pair[1] > pair[0]).map(|pair| {
        let start = pair[0];
        let marks = if kind == BlockKind::CodeBlock { Marks::NONE } else { doc.marks_of(start) };
        let link = decorations.links.iter().any(|(link, _)| link.contains(&start));
        let marked = decorations.marked.as_ref().is_some_and(|marked| marked.contains(&start));
        let is_emoji = emoji.iter().any(|cluster| cluster.start == start - range.start);
        let chip = doc.atoms().iter().find(|(atom, _)| atom.contains(&start)).and_then(|(_, atom)| match atom {
            Atom::Mention { .. } => Some(true),
            Atom::Timestamp { .. } => Some(false),
            Atom::Emoji { .. } => None,
        });
        let mut font = if kind == BlockKind::CodeBlock || marks.contains(Marks::CODE) { style.mono.clone() } else { style.font.clone() };
        if marks.contains(Marks::BOLD) {
            font.weight = FontWeight::BOLD;
        } else if chip == Some(true) {
            font.weight = FontWeight::SEMIBOLD;
        }
        if marks.contains(Marks::ITALIC) {
            font.style = FontStyle::Italic;
        }
        let color = if is_emoji { gpui::transparent_black() } else if link || chip == Some(true) { style.link } else { style.color };
        let line_color = if link { style.link } else { style.color };
        TextRun {
            len: pair[1] - start,
            font,
            color,
            background_color: if chip.is_some() { Some(style.chip) } else { marks.contains(Marks::CODE).then_some(style.code_background) },
            underline: (marks.contains(Marks::UNDERLINE) || link || marked)
                .then_some(UnderlineStyle { thickness: px(1.), color: Some(line_color), wavy: false }),
            strikethrough: marks.contains(Marks::STRIKE).then_some(StrikethroughStyle { thickness: px(1.), color: Some(line_color) }),
        }
    }).collect()
}
