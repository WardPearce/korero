//! Reads chat markup into a [`RichDoc`].
//!
//! The server only stores markup from its allowlist (`backend/src/security/html.ts`): `p br
//! strong b em i u s del code pre blockquote ul ol li a span`. This is a small tolerant reader
//! for that subset, not a general HTML parser. Other tags keep their text, except those whose
//! content is never chat text, which are dropped with it.

use std::ops::Range;

use super::doc::{is_custom_emoji_id, Atom, BlockKind, Marks, MentionKind, RichDoc, EMOJI_PLACEHOLDER};

pub struct Parsed {
    pub doc: RichDoc,
    /// Link targets by text range, for `<a href>` whose text may not be the URL.
    pub links: Vec<(Range<usize>, String)>,
}

/// Elements whose content is never shown, as on the server.
const DROPPED: [&str; 8] = ["script", "style", "template", "iframe", "object", "textarea", "title", "svg"];

#[derive(Default)]
struct Reader {
    doc: RichDoc,
    links: Vec<(Range<usize>, String)>,
    /// Open block containers, innermost last: `pre`, `blockquote`, `ul`, `ol`.
    blocks: Vec<&'static str>,
    marks: [usize; 5],
    link: Option<(usize, String)>,
    /// Whether a line has been started that text can go into.
    open: bool,
    /// Whether the document has its first line yet ([`RichDoc::default`] starts with one empty line).
    started: bool,
    dropping: Option<String>,
    /// Open `span`s, innermost last, so a closing tag finds the mention or emoji it ends.
    spans: Vec<Span>,
}

enum Span {
    Plain,
    /// Its text is the emoji's `:name:`, collected rather than shown.
    Emoji { id: String, name: String },
    Mention { kind: MentionKind, target: String, start: usize },
}

impl Reader {
    fn kind(&self) -> BlockKind {
        for block in self.blocks.iter().rev() {
            match *block {
                "pre" => return BlockKind::CodeBlock,
                "ul" => return BlockKind::Bullet,
                "ol" => return BlockKind::Ordered,
                "blockquote" => return BlockKind::Quote,
                _ => {}
            }
        }
        BlockKind::Paragraph
    }

    fn current_marks(&self) -> Marks {
        if self.kind() == BlockKind::CodeBlock {
            return Marks::NONE;
        }
        const ORDER: [Marks; 5] = [Marks::BOLD, Marks::ITALIC, Marks::UNDERLINE, Marks::STRIKE, Marks::CODE];
        ORDER.iter().zip(self.marks).filter(|(_, depth)| *depth > 0).fold(Marks::NONE, |marks, (mark, _)| marks.with(*mark))
    }

    /// Starts a new line of the current kind, unless one was just started and is still empty.
    fn start_line(&mut self) {
        let kind = self.kind();
        let last = self.doc.line_index(self.doc.len());
        if !self.started || (self.open && self.doc.line_range(last).is_empty()) {
            self.started = true;
        } else {
            let end = self.doc.len();
            self.doc.replace(end..end, "\n", Marks::NONE);
        }
        let last = self.doc.line_index(self.doc.len());
        self.doc.set_kind(last, kind);
        self.open = true;
    }

    fn end_line(&mut self) {
        self.open = false;
    }

    fn text(&mut self, text: &str) {
        if let Some(Span::Emoji { name, .. }) = self.spans.iter_mut().rev().find(|span| matches!(span, Span::Emoji { .. })) {
            name.push_str(text);
            return;
        }
        self.push_text(text);
    }

    fn push_text(&mut self, text: &str) {
        let code = self.kind() == BlockKind::CodeBlock;
        let text = if code { text.to_owned() } else { collapse(text) };
        if !self.open {
            if text.trim().is_empty() {
                return;
            }
            self.start_line();
        }
        let marks = self.current_marks();
        let end = self.doc.len();
        self.doc.replace(end..end, &text, marks);
    }

    fn open_tag(&mut self, name: &str, attributes: &str) {
        match name {
            "p" | "li" | "div" => self.start_line(),
            "pre" => {
                self.blocks.push("pre");
                self.start_line();
            }
            "blockquote" => self.blocks.push("blockquote"),
            "ul" => self.blocks.push("ul"),
            "ol" => self.blocks.push("ol"),
            "br" => {
                if !self.open {
                    self.start_line();
                }
                let end = self.doc.len();
                self.doc.replace(end..end, "\n", Marks::NONE);
            }
            "a" => self.link = attribute(attributes, "href").map(|href| (self.doc.len(), href)),
            "span" => {
                let inside_atom = self.spans.iter().any(|span| !matches!(span, Span::Plain));
                let span = if inside_atom || self.kind() == BlockKind::CodeBlock {
                    Span::Plain
                } else if let Some(id) = attribute(attributes, "data-emoji").filter(|id| is_custom_emoji_id(id)) {
                    Span::Emoji { id, name: String::new() }
                } else if let Some((kind, target)) = attribute(attributes, "data-mention").and_then(|value| MentionKind::parse(&value)) {
                    if !self.open {
                        self.start_line();
                    }
                    Span::Mention { kind, target, start: self.doc.len() }
                } else {
                    Span::Plain
                };
                self.spans.push(span);
            }
            _ => {
                if let Some(index) = mark_index(name) {
                    self.marks[index] += 1;
                }
            }
        }
    }

    fn close_tag(&mut self, name: &str) {
        match name {
            "p" | "li" | "div" => self.end_line(),
            "pre" | "blockquote" | "ul" | "ol" => {
                if let Some(index) = self.blocks.iter().rposition(|block| *block == name) {
                    self.blocks.truncate(index);
                }
                self.end_line();
            }
            "span" => match self.spans.pop() {
                Some(Span::Emoji { id, name }) => {
                    let name = name.trim().trim_matches(':').to_owned();
                    if !self.open {
                        self.start_line();
                    }
                    let end = self.doc.len();
                    let marks = self.current_marks();
                    self.doc.insert_atom(end..end, EMOJI_PLACEHOLDER, marks, Atom::Emoji { id, name });
                }
                Some(Span::Mention { kind, target, start }) => {
                    let end = self.doc.len();
                    let text = &self.doc.text()[start.min(end)..end];
                    if !text.is_empty() && !text.contains('\n') {
                        let label = text.strip_prefix('@').unwrap_or(text).to_owned();
                        let text = text.to_owned();
                        let marks = self.doc.marks_of(start);
                        self.doc.insert_atom(start..end, &text, marks, Atom::Mention { kind, target, label });
                    }
                }
                _ => {}
            },
            "a" => {
                if let Some((start, href)) = self.link.take() {
                    if start < self.doc.len() {
                        self.links.push((start..self.doc.len(), href));
                    }
                }
            }
            _ => {
                if let Some(index) = mark_index(name) {
                    self.marks[index] = self.marks[index].saturating_sub(1);
                }
            }
        }
    }
}

fn mark_index(name: &str) -> Option<usize> {
    match name {
        "strong" | "b" => Some(0),
        "em" | "i" => Some(1),
        "u" => Some(2),
        "s" | "del" | "strike" => Some(3),
        "code" => Some(4),
        _ => None,
    }
}

/// Collapses whitespace runs to one space, as a browser does outside `pre`.
fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for ch in text.chars() {
        if ch.is_ascii_whitespace() {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(ch);
            space = false;
        }
    }
    out
}

/// The decoded value of attribute `name`, quoted with `"` or `'`, or unquoted.
fn attribute(attributes: &str, name: &str) -> Option<String> {
    let mut rest = attributes;
    while let Some(index) = rest.find(name) {
        let before = rest[..index].chars().last();
        let after = rest[index + name.len()..].trim_start();
        rest = &rest[index + name.len()..];
        if before.is_some_and(|ch| !ch.is_ascii_whitespace()) || !after.starts_with('=') {
            continue;
        }
        let value = after[1..].trim_start();
        let (value, _) = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => value[1..].split_once(quote)?,
            _ => (value.split(|ch: char| ch.is_ascii_whitespace()).next().unwrap_or(""), ""),
        };
        return Some(decode(value));
    }
    None
}

/// Decodes the character references chat markup uses.
pub fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        rest = &rest[index..];
        let Some(end) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            _ => entity.strip_prefix('#').and_then(|number| match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => number.parse().ok(),
            }).and_then(char::from_u32),
        };
        match decoded {
            Some(ch) => {
                out.push(ch);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn parse(html: &str) -> Parsed {
    let mut reader = Reader::default();
    let mut rest = html;
    while !rest.is_empty() {
        let Some(index) = rest.find('<') else {
            if reader.dropping.is_none() {
                reader.text(&decode(rest));
            }
            break;
        };
        if index > 0 && reader.dropping.is_none() {
            reader.text(&decode(&rest[..index]));
        }
        rest = &rest[index..];
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |end| &rest[end + 3..]);
            continue;
        }
        let Some(end) = rest.find('>') else {
            if reader.dropping.is_none() {
                reader.text(&decode(rest));
            }
            break;
        };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let closing = tag.starts_with('/');
        let tag = tag.trim_start_matches('/').trim_end_matches('/');
        let name_end = tag.find(|ch: char| ch.is_ascii_whitespace()).unwrap_or(tag.len());
        let name = tag[..name_end].to_ascii_lowercase();
        if let Some(dropping) = &reader.dropping {
            if closing && *dropping == name {
                reader.dropping = None;
            }
            continue;
        }
        if closing {
            reader.close_tag(&name);
        } else if DROPPED.contains(&name.as_str()) {
            reader.dropping = Some(name);
        } else {
            reader.open_tag(&name, &tag[name_end..]);
        }
    }
    Parsed { doc: reader.doc, links: reader.links }
}
