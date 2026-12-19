//! The composer's document: text whose lines are blocks (paragraph, list item, quote, code) and
//! whose characters carry inline marks (bold, italic …).
//!
//! It is stored flat, as the text with `\n` between blocks, one [`Marks`] per byte and one
//! [`BlockKind`] per line, so editor positions are plain UTF-8 offsets into [`RichDoc::text`].
//!
//! [`Atom`]s are ranges edited as one piece: mentions (whose text is their `@label`), server emojis
//! (one [`EMOJI_PLACEHOLDER`] the layout paints the emoji's image over) and, in messages being
//! read, timestamps (their formatted time). [`RichDoc::plain`] gives what a message sends as
//! `text`, with each emoji spelled `:name:`; [`RichDoc::to_html`] gives its `html`, whose visible
//! text matches it, as the server requires (`sanitizeChatHtmlFor`).

use std::ops::{BitOr, Range};

/// Inline formatting, as a set.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Hash)]
pub struct Marks(u8);

impl Marks {
    pub const NONE: Self = Self(0);
    pub const BOLD: Self = Self(1);
    pub const ITALIC: Self = Self(2);
    pub const UNDERLINE: Self = Self(4);
    pub const STRIKE: Self = Self(8);
    pub const CODE: Self = Self(16);

    /// Opening tags in nesting order, outermost first.
    const TAGS: [(Marks, &'static str); 5] =
        [(Self::BOLD, "strong"), (Self::ITALIC, "em"), (Self::UNDERLINE, "u"), (Self::STRIKE, "s"), (Self::CODE, "code")];

    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Adds `mark`, keeping inline code exclusive: code drops the others, and nothing joins code.
    pub fn with(self, mark: Self) -> Self {
        if mark.contains(Self::CODE) {
            Self::CODE
        } else if self.contains(Self::CODE) {
            self
        } else {
            self | mark
        }
    }
}

impl BitOr for Marks {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum BlockKind {
    #[default]
    Paragraph,
    CodeBlock,
    Quote,
    Bullet,
    Ordered,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum MentionKind {
    Account,
    Role,
}

impl MentionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Role => "role",
        }
    }

    /// Splits a `data-mention` value such as `account:<id>` (`parseMention` in `mentions.ts`).
    pub fn parse(value: &str) -> Option<(Self, String)> {
        let (kind, target) = value.split_once(':')?;
        let kind = match kind {
            "account" => Self::Account,
            "role" => Self::Role,
            _ => return None,
        };
        (!target.is_empty()).then(|| (kind, target.to_owned()))
    }
}

/// An inline piece edited and deleted as a whole.
#[derive(Clone, PartialEq, Debug)]
pub enum Atom {
    /// `<span data-mention="kind:target">@label</span>`; its text is `@label`.
    Mention { kind: MentionKind, target: String, label: String },
    /// `<span data-emoji="id">:name:</span>`; its text is [`EMOJI_PLACEHOLDER`].
    Emoji { id: String, name: String },
    /// A `<t:seconds:style>` token shown as a local time. Only in messages being read.
    Timestamp { seconds: i64, style: char },
}

/// Stands in for a server emoji in [`RichDoc::text`]: an emoji-width character the layout paints over.
pub const EMOJI_PLACEHOLDER: &str = "\u{2B1C}";

/// Whether `value` is a custom emoji ID (`isCustomEmojiId` in `custom-emojis.ts`).
pub fn is_custom_emoji_id(value: &str) -> bool {
    value.len() == 36 && value.char_indices().all(|(index, ch)| match index {
        8 | 13 | 18 | 23 => ch == '-',
        _ => ch.is_ascii_digit() || ('a'..='f').contains(&ch),
    })
}

/// One block of the document.
pub struct Line<'a> {
    /// Byte range in [`RichDoc::text`], without the line break.
    pub range: Range<usize>,
    pub kind: BlockKind,
    pub text: &'a str,
}

#[derive(Clone, PartialEq, Debug)]
pub struct RichDoc {
    text: String,
    marks: Vec<Marks>,
    kinds: Vec<BlockKind>,
    /// Sorted, non-overlapping, never empty and never across a line break.
    atoms: Vec<(Range<usize>, Atom)>,
}

impl Default for RichDoc {
    fn default() -> Self {
        Self { text: String::new(), marks: Vec::new(), kinds: vec![BlockKind::Paragraph], atoms: Vec::new() }
    }
}

impl RichDoc {
    pub fn from_plain(text: &str) -> Self {
        let mut doc = Self::default();
        doc.replace(0..0, text, Marks::NONE);
        doc
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.kinds == [BlockKind::Paragraph]
    }

    pub fn lines(&self) -> std::vec::IntoIter<Line<'_>> {
        let mut start = 0;
        let mut lines = Vec::with_capacity(self.kinds.len());
        for (index, text) in self.text.split('\n').enumerate() {
            let range = start..start + text.len();
            start = range.end + 1;
            lines.push(Line { range, kind: self.kinds[index], text });
        }
        lines.into_iter()
    }

    /// The index of the line holding `offset`.
    pub fn line_index(&self, offset: usize) -> usize {
        self.text[..offset.min(self.text.len())].matches('\n').count()
    }

    /// The byte range of line `index`, without its line break.
    pub fn line_range(&self, index: usize) -> Range<usize> {
        self.lines().nth(index).map_or(self.len()..self.len(), |line| line.range)
    }

    pub fn kind(&self, line: usize) -> BlockKind {
        self.kinds.get(line).copied().unwrap_or_default()
    }

    /// Whether the draft has anything `text` alone can't carry.
    pub fn is_formatted(&self) -> bool {
        self.kinds.iter().any(|kind| *kind != BlockKind::Paragraph) || self.marks.iter().any(|marks| !marks.is_empty())
            || !self.atoms.is_empty()
    }

    pub fn atoms(&self) -> &[(Range<usize>, Atom)] {
        &self.atoms
    }

    /// The atom `offset` falls strictly inside, where a caret can't go.
    pub fn atom_around(&self, offset: usize) -> Option<Range<usize>> {
        self.atoms.iter().find(|(range, _)| range.start < offset && offset < range.end).map(|(range, _)| range.clone())
    }

    /// `range` grown to cover every atom it cuts into.
    pub fn expand_to_atoms(&self, range: Range<usize>) -> Range<usize> {
        let start = self.atom_around(range.start).map_or(range.start, |atom| atom.start);
        let end = self.atom_around(range.end).map_or(range.end, |atom| atom.end);
        start..end.max(start)
    }

    /// The text of `range` as a message sends it: server emojis spelled `:name:`.
    pub fn plain(&self, range: Range<usize>) -> String {
        let range = range.start.min(self.len())..range.end.min(self.len());
        let mut out = String::with_capacity(range.len());
        let mut from = range.start;
        for (atom, kind) in &self.atoms {
            if atom.end <= range.start || atom.start >= range.end {
                continue;
            }
            if let Atom::Emoji { name, .. } = kind {
                out.push_str(&self.text[from..atom.start.max(from)]);
                out.push_str(&format!(":{name}:"));
                from = atom.end.min(range.end);
            }
        }
        out.push_str(&self.text[from.min(range.end)..range.end]);
        out
    }

    /// The whole document as a message's `text`.
    pub fn plain_text(&self) -> String {
        self.plain(0..self.len())
    }

    /// Replaces `range` with `text` as one atom whose characters take `marks`.
    pub fn insert_atom(&mut self, range: Range<usize>, text: &str, marks: Marks, atom: Atom) {
        debug_assert!(!text.is_empty() && !text.contains('\n'));
        let range = self.expand_to_atoms(range);
        self.replace(range.clone(), text, marks);
        let atom_range = range.start..range.start + text.len();
        let index = self.atoms.partition_point(|(existing, _)| existing.start < atom_range.start);
        self.atoms.insert(index, (atom_range, atom));
    }

    /// Replaces `range` with `new`, whose characters take `marks`. Line breaks in `new` start
    /// blocks of the same kind as the line they split; removed breaks merge into the first line.
    /// Atoms `range` touches the inside of are dropped (their text stays).
    pub fn replace(&mut self, range: Range<usize>, new: &str, marks: Marks) {
        let range = range.start.min(self.len())..range.end.min(self.len());
        let delta = new.len() as isize - range.len() as isize;
        self.atoms.retain_mut(|(atom, _)| {
            let cut = if range.is_empty() { atom.start < range.start && range.start < atom.end }
                else { atom.start < range.end && range.start < atom.end };
            if cut {
                return false;
            }
            if atom.start >= range.end {
                *atom = (atom.start as isize + delta) as usize..(atom.end as isize + delta) as usize;
            }
            true
        });
        let line = self.line_index(range.start);
        let removed = self.text[range.clone()].matches('\n').count();
        let kind = self.kinds[line];
        let added = new.matches('\n').count();
        self.kinds.splice(line + 1..line + 1 + removed, std::iter::repeat_n(kind, added));
        let marks = if kind == BlockKind::CodeBlock { Marks::NONE } else { marks };
        self.marks.splice(range.clone(), new.bytes().map(|byte| if byte == b'\n' { Marks::NONE } else { marks }));
        self.text.replace_range(range, new);
    }

    /// Whether every character in `range` (line breaks aside) has `mark`. False when empty.
    pub fn has_mark(&self, range: Range<usize>, mark: Marks) -> bool {
        let mut any = false;
        for (offset, byte) in self.text.as_bytes()[range.clone()].iter().enumerate() {
            if *byte == b'\n' {
                continue;
            }
            any = true;
            if !self.marks[range.start + offset].contains(mark) {
                return false;
            }
        }
        any
    }

    /// Removes `mark` from `range` when all of it has the mark, and adds it otherwise.
    pub fn toggle_mark(&mut self, range: Range<usize>, mark: Marks) {
        let remove = self.has_mark(range.clone(), mark);
        let code_lines: Vec<_> = self.lines().filter(|line| line.kind == BlockKind::CodeBlock).map(|line| line.range).collect();
        for offset in range {
            if self.text.as_bytes()[offset] == b'\n' || code_lines.iter().any(|line| line.contains(&offset)) {
                continue;
            }
            let marks = &mut self.marks[offset];
            *marks = if remove { marks.without(mark) } else { marks.with(mark) };
        }
    }

    pub(super) fn clear_marks(&mut self, range: Range<usize>) {
        self.marks[range].fill(Marks::NONE);
    }

    /// Sets every line touching `range` to `kind`, or back to paragraphs when they all are already.
    pub fn toggle_block(&mut self, range: Range<usize>, kind: BlockKind) {
        let lines = self.line_index(range.start)..=self.line_index(range.end);
        let target = if self.kinds[lines.clone()].iter().all(|line| *line == kind) { BlockKind::Paragraph } else { kind };
        for line in lines {
            self.set_kind(line, target);
        }
    }

    pub fn set_kind(&mut self, line: usize, kind: BlockKind) {
        self.kinds[line] = kind;
        if kind == BlockKind::CodeBlock {
            let range = self.line_range(line);
            self.marks[range].fill(Marks::NONE);
        }
    }

    /// The marks a character typed at `offset` takes: those of the character before it on the
    /// same line, or else the one after it. Inline code doesn't extend past its end, so typing
    /// after it leaves the code.
    pub fn marks_at(&self, offset: usize) -> Marks {
        let line = self.line_range(self.line_index(offset));
        if offset > line.start {
            let before = self.marks[offset - 1];
            let after = if offset < line.end { self.marks[offset] } else { Marks::NONE };
            if before.contains(Marks::CODE) && !after.contains(Marks::CODE) { Marks::NONE } else { before }
        } else if offset < line.end {
            self.marks[offset]
        } else {
            Marks::NONE
        }
    }

    /// The marks on the character at `offset`.
    pub fn marks_of(&self, offset: usize) -> Marks {
        self.marks.get(offset).copied().unwrap_or_default()
    }

    /// The marks every character of `range` has, or [`RichDoc::marks_at`] when it is empty.
    pub fn common_marks(&self, range: Range<usize>) -> Marks {
        if range.is_empty() {
            return self.marks_at(range.start);
        }
        [Marks::BOLD, Marks::ITALIC, Marks::UNDERLINE, Marks::STRIKE, Marks::CODE].into_iter()
            .filter(|mark| self.has_mark(range.clone(), *mark))
            .fold(Marks::NONE, |marks, mark| marks | mark)
    }

    /// `range` split into stretches of equal marks.
    pub fn runs(&self, range: Range<usize>) -> Vec<(Range<usize>, Marks)> {
        let mut runs: Vec<(Range<usize>, Marks)> = Vec::new();
        for offset in range {
            let marks = self.marks[offset];
            match runs.last_mut() {
                Some((run, last)) if *last == marks => run.end = offset + 1,
                _ => runs.push((offset..offset + 1, marks)),
            }
        }
        runs
    }

    /// Chat markup in the form TipTap writes: `<p>` paragraphs, list items holding a `<p>`, one
    /// `<pre><code>` per run of code lines. Blank paragraphs at either end are left out.
    pub fn to_html(&self) -> String {
        let lines: Vec<_> = self.lines().collect();
        let blank = |line: &Line| line.kind == BlockKind::Paragraph && line.text.trim().is_empty();
        let first = lines.iter().position(|line| !blank(line)).unwrap_or(lines.len());
        let last = lines.iter().rposition(|line| !blank(line)).map_or(first, |index| index + 1);
        let lines = &lines[first..last];

        let mut html = String::new();
        let mut index = 0;
        while index < lines.len() {
            let kind = lines[index].kind;
            let end = index + lines[index..].iter().take_while(|line| line.kind == kind).count();
            let group = &lines[index..end];
            match kind {
                // Lines in a row are one paragraph with line breaks, as TipTap writes Shift+Enter.
                BlockKind::Paragraph => self.paragraph(&mut html, group),
                BlockKind::CodeBlock => {
                    html.push_str("<pre><code>");
                    let code: Vec<_> = group.iter().map(|line| escape(&self.plain(line.range.clone()))).collect();
                    html.push_str(&code.join("\n"));
                    html.push_str("</code></pre>");
                }
                BlockKind::Quote => {
                    html.push_str("<blockquote>");
                    self.paragraph(&mut html, group);
                    html.push_str("</blockquote>");
                }
                BlockKind::Bullet | BlockKind::Ordered => {
                    let tag = if kind == BlockKind::Bullet { "ul" } else { "ol" };
                    html.push_str(&format!("<{tag}>"));
                    for line in group {
                        html.push_str("<li>");
                        self.paragraph(&mut html, std::slice::from_ref(line));
                        html.push_str("</li>");
                    }
                    html.push_str(&format!("</{tag}>"));
                }
            }
            index = end;
        }
        html
    }

    /// One `<p>` holding `lines`, separated by `<br>`.
    fn paragraph(&self, html: &mut String, lines: &[Line]) {
        html.push_str("<p>");
        for (index, line) in lines.iter().enumerate() {
            if index > 0 {
                html.push_str("<br>");
            }
            self.inline(html, line);
        }
        html.push_str("</p>");
    }

    fn inline(&self, html: &mut String, line: &Line) {
        let mut segments: Vec<(Range<usize>, Marks)> = Vec::new();
        for (range, marks) in self.runs(line.range.clone()) {
            let mut start = range.start;
            for (atom, _) in &self.atoms {
                for edge in [atom.start, atom.end] {
                    if start < edge && edge < range.end {
                        segments.push((start..edge, marks));
                        start = edge;
                    }
                }
            }
            segments.push((start..range.end, marks));
        }
        for (range, marks) in segments {
            let atom = self.atoms.iter().find(|(atom, _)| atom.start <= range.start && range.start < atom.end);
            if atom.is_some_and(|(atom, _)| atom.start != range.start) {
                continue;
            }
            let tags: Vec<_> = Marks::TAGS.iter().filter(|(mark, _)| marks.contains(*mark)).map(|(_, tag)| *tag).collect();
            tags.iter().for_each(|tag| html.push_str(&format!("<{tag}>")));
            match atom {
                Some((atom, Atom::Mention { kind, target, .. })) => html.push_str(&format!(
                    "<span data-mention=\"{}:{}\">{}</span>", kind.as_str(), escape_attribute(target), escape(&self.text[atom.clone()]),
                )),
                Some((_, Atom::Emoji { id, name })) => html.push_str(&format!(
                    "<span data-emoji=\"{}\">:{}:</span>", escape_attribute(id), escape(name),
                )),
                _ => html.push_str(&escape(&self.text[range])),
            }
            tags.iter().rev().for_each(|tag| html.push_str(&format!("</{tag}>")));
        }
    }

    /// Mentions in the document, deduplicated and capped at the server's per-message limits
    /// (`collectMentions` in `mentions.ts`).
    pub fn mentions(&self) -> (Vec<String>, Vec<String>) {
        let (mut accounts, mut roles) = (Vec::new(), Vec::new());
        for (_, atom) in &self.atoms {
            if let Atom::Mention { kind, target, .. } = atom {
                let (list, limit) = match kind {
                    MentionKind::Account => (&mut accounts, 20),
                    MentionKind::Role => (&mut roles, 5),
                };
                if list.len() < limit && !list.contains(target) {
                    list.push(target.clone());
                }
            }
        }
        (accounts, roles)
    }
}

fn escape_attribute(text: &str) -> String {
    escape(text).replace('"', "&quot;")
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
