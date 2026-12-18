//! The composer's document: text whose lines are blocks (paragraph, list item, quote, code) and
//! whose characters carry inline marks (bold, italic …).
//!
//! It is stored flat, as the text with `\n` between blocks, one [`Marks`] per byte and one
//! [`BlockKind`] per line, so editor positions are plain UTF-8 offsets into [`RichDoc::text`].
//! That text is exactly what a message sends as `text`; [`RichDoc::to_html`] gives its `html`,
//! whose visible text matches it, as the server requires (`sanitizeChatHtmlFor`).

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
}

impl Default for RichDoc {
    fn default() -> Self {
        Self { text: String::new(), marks: Vec::new(), kinds: vec![BlockKind::Paragraph] }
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
    }

    /// Replaces `range` with `new`, whose characters take `marks`. Line breaks in `new` start
    /// blocks of the same kind as the line they split; removed breaks merge into the first line.
    pub fn replace(&mut self, range: Range<usize>, new: &str, marks: Marks) {
        let range = range.start.min(self.len())..range.end.min(self.len());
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
            let end = if kind == BlockKind::Paragraph {
                index + 1
            } else {
                index + lines[index..].iter().take_while(|line| line.kind == kind).count()
            };
            let group = &lines[index..end];
            match kind {
                BlockKind::Paragraph => self.paragraph(&mut html, &group[0]),
                BlockKind::CodeBlock => {
                    html.push_str("<pre><code>");
                    let code: Vec<_> = group.iter().map(|line| escape(line.text)).collect();
                    html.push_str(&code.join("\n"));
                    html.push_str("</code></pre>");
                }
                BlockKind::Quote => {
                    html.push_str("<blockquote>");
                    group.iter().for_each(|line| self.paragraph(&mut html, line));
                    html.push_str("</blockquote>");
                }
                BlockKind::Bullet | BlockKind::Ordered => {
                    let tag = if kind == BlockKind::Bullet { "ul" } else { "ol" };
                    html.push_str(&format!("<{tag}>"));
                    for line in group {
                        html.push_str("<li>");
                        self.paragraph(&mut html, line);
                        html.push_str("</li>");
                    }
                    html.push_str(&format!("</{tag}>"));
                }
            }
            index = end;
        }
        html
    }

    fn paragraph(&self, html: &mut String, line: &Line) {
        html.push_str("<p>");
        for (range, marks) in self.runs(line.range.clone()) {
            let tags: Vec<_> = Marks::TAGS.iter().filter(|(mark, _)| marks.contains(*mark)).map(|(_, tag)| *tag).collect();
            tags.iter().for_each(|tag| html.push_str(&format!("<{tag}>")));
            html.push_str(&escape(&self.text[range]));
            tags.iter().rev().for_each(|tag| html.push_str(&format!("</{tag}>")));
        }
        html.push_str("</p>");
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
