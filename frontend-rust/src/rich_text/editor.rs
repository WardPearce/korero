//! A multi-line WYSIWYG editor for chat formatting, built on GPUI's platform input handler so
//! it gets IME composition, the caret, selection and the usual editing keys.
//!
//! Adapted from GPUI's `examples/input.rs`, made multi-line and wrapping, with a [`RichDoc`] in
//! place of a string. Typed text takes the marks at the caret, or those toggled on with the
//! toolbar since the caret last moved.

use crate::i18n::t;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    actions, div, point, prelude::*, px, App, Bounds, ClipboardEntry, ClipboardItem, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, KeyBinding,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle, SharedString, Style,
    UTF16Selection, Window,
};
use unicode_segmentation::UnicodeSegmentation;

use super::doc::{Atom, BlockKind, Marks, RichDoc};
use super::layout::{Decorations, Layout, Style as TextStyle};
use crate::components::{ContextMenu, Menu, MenuItem};
use crate::theme;

actions!(
    rich_editor,
    [
        Backspace, Delete, DeleteWordLeft, Left, Right, Up, Down, WordLeft, WordRight, SelectLeft, SelectRight, SelectUp,
        SelectDown, SelectWordLeft, SelectWordRight, SelectAll, Home, End, SelectHome, SelectEnd, DocumentStart, DocumentEnd,
        Paste, Cut, Copy, Submit, Newline, Cancel, ToggleBold, ToggleItalic, ToggleUnderline, ToggleStrike, ToggleCode,
        Complete,
    ]
);

const CONTEXT: &str = "RichEditor";

/// Cmd on macOS and Ctrl elsewhere: GPUI's `secondary-`, which `KeyBinding::new` can't resolve.
macro_rules! secondary {
    ($key:literal) => {
        if cfg!(target_os = "macos") { concat!("cmd-", $key) } else { concat!("ctrl-", $key) }
    };
}

pub fn bind_keys(cx: &mut App) {
    let context = Some(CONTEXT);
    let bindings = [
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("shift-backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, context),
        KeyBinding::new("alt-backspace", DeleteWordLeft, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new(if cfg!(target_os = "macos") { "alt-left" } else { "ctrl-left" }, WordLeft, context),
        KeyBinding::new(if cfg!(target_os = "macos") { "alt-right" } else { "ctrl-right" }, WordRight, context),
        KeyBinding::new(if cfg!(target_os = "macos") { "alt-shift-left" } else { "ctrl-shift-left" }, SelectWordLeft, context),
        KeyBinding::new(if cfg!(target_os = "macos") { "alt-shift-right" } else { "ctrl-shift-right" }, SelectWordRight, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("cmd-left", Home, context),
        KeyBinding::new("cmd-right", End, context),
        KeyBinding::new("shift-home", SelectHome, context),
        KeyBinding::new("shift-end", SelectEnd, context),
        KeyBinding::new("ctrl-home", DocumentStart, context),
        KeyBinding::new("ctrl-end", DocumentEnd, context),
        KeyBinding::new(secondary!("a"), SelectAll, context),
        KeyBinding::new(secondary!("v"), Paste, context),
        KeyBinding::new("shift-insert", Paste, context),
        KeyBinding::new(secondary!("x"), Cut, context),
        KeyBinding::new(secondary!("c"), Copy, context),
        KeyBinding::new("enter", Submit, context),
        KeyBinding::new("shift-enter", Newline, context),
        KeyBinding::new("escape", Cancel, context),
        KeyBinding::new("tab", Complete, context),
        KeyBinding::new(secondary!("b"), ToggleBold, context),
        KeyBinding::new(secondary!("i"), ToggleItalic, context),
        KeyBinding::new(secondary!("u"), ToggleUnderline, context),
        KeyBinding::new(secondary!("shift-x"), ToggleStrike, context),
        KeyBinding::new(secondary!("e"), ToggleCode, context),
    ];
    cx.bind_keys(bindings);
}

pub enum EditorEvent {
    /// The text changed through typing, pasting or deleting.
    Changed,
    /// Enter was pressed.
    Submit,
    /// Escape was pressed.
    Cancel,
    /// The clipboard held files or images rather than text.
    PasteFiles(ClipboardItem),
    /// The editor gained or lost keyboard focus; see [`RichEditor::is_focused`].
    Focus,
}

/// Keys for a suggestion list, sent while [`RichEditor::capture_navigation`] is on.
pub enum SuggestionKey {
    /// Up (`-1`) or Down (`1`).
    Navigate(i32),
    /// Tab.
    Complete,
}

pub struct RichEditor {
    focus_handle: FocusHandle,
    doc: RichDoc,
    selected: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    /// Marks for the next typed text, set by the toolbar while the selection is empty.
    pending: Option<Marks>,
    placeholder: SharedString,
    disabled: bool,
    max_len: usize,
    selecting: bool,
    /// The x position Up and Down keep to.
    goal_x: Option<Pixels>,
    scroll: ScrollHandle,
    max_height: Pixels,
    reveal_caret: bool,
    focused: bool,
    /// Up, Down and Tab go to the owner, as for a suggestion list under the caret.
    capture_navigation: bool,
    layout: Option<(Rc<Layout>, Bounds<Pixels>)>,
}

impl EventEmitter<EditorEvent> for RichEditor {}
impl EventEmitter<SuggestionKey> for RichEditor {}

impl Focusable for RichEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl RichEditor {
    pub fn new(max_len: usize, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            doc: RichDoc::default(),
            selected: 0..0,
            reversed: false,
            marked: None,
            pending: None,
            placeholder: SharedString::default(),
            disabled: false,
            max_len,
            selecting: false,
            goal_x: None,
            scroll: ScrollHandle::new(),
            max_height: px(150.),
            reveal_caret: false,
            focused: false,
            capture_navigation: false,
            layout: None,
        }
    }

    pub fn doc(&self) -> &RichDoc {
        &self.doc
    }

    /// Replaces the document and puts the caret at its end.
    pub fn set_doc(&mut self, doc: RichDoc, cx: &mut Context<Self>) {
        let end = doc.len();
        self.doc = doc;
        self.selected = end..end;
        self.reversed = false;
        self.marked = None;
        self.pending = None;
        self.reveal_caret = true;
        cx.notify();
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>) {
        self.placeholder = placeholder.into();
    }

    /// Sends Up, Down and Tab to the owner as [`EditorEvent`]s instead of moving the caret.
    pub fn capture_navigation(&mut self, capture: bool) {
        self.capture_navigation = capture;
    }

    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    /// Inserts text at the caret, replacing the selection, as if typed.
    pub fn insert_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let range = self.selected.clone();
        self.replace(range, text, cx);
    }

    /// Inserts `atom`, whose text is `text`, in place of `range` (the selection when `None`),
    /// followed by `after`. Inside code it goes in as its plain text instead.
    pub fn insert_atom(&mut self, range: Option<Range<usize>>, text: &str, atom: Atom, after: &str, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let range = self.doc.expand_to_atoms(range.unwrap_or_else(|| self.selected.clone()));
        let marks = self.pending.take().unwrap_or_else(|| self.doc.marks_at(range.start));
        let code = self.doc.kind(self.doc.line_index(range.start)) == BlockKind::CodeBlock || marks.contains(Marks::CODE);
        if code {
            let plain = match &atom {
                Atom::Emoji { name, .. } => format!(":{name}:"),
                _ => text.to_owned(),
            };
            self.replace(range, &format!("{plain}{after}"), cx);
            return;
        }
        let room = self.max_len.saturating_sub(self.doc.text().chars().count() - self.doc.text()[range.clone()].chars().count());
        if text.chars().count() + after.chars().count() > room {
            return;
        }
        self.doc.insert_atom(range.clone(), text, marks, atom);
        let mut caret = range.start + text.len();
        if !after.is_empty() {
            self.doc.replace(caret..caret, after, marks);
            caret += after.len();
        }
        self.selected = caret..caret;
        self.reversed = false;
        self.goal_x = None;
        self.reveal_caret = true;
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    /// The caret's offset, and the text of its line before it.
    pub fn text_before_caret(&self) -> (usize, &str) {
        let caret = self.cursor();
        let line = self.line_bounds();
        (caret, &self.doc.text()[line.start..caret.max(line.start)])
    }

    /// Whether the selection is a caret.
    pub fn caret_only(&self) -> bool {
        self.selected.is_empty() && self.marked.is_none()
    }

    /// The inline marks the toolbar shows as on, and the caret line's block kind.
    pub fn active_formats(&self) -> (Marks, BlockKind) {
        let marks = match self.pending {
            Some(marks) if self.selected.is_empty() => marks,
            _ => self.doc.common_marks(self.selected.clone()),
        };
        (marks, self.doc.kind(self.doc.line_index(self.cursor())))
    }

    pub fn toggle_mark(&mut self, mark: Marks, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if self.selected.is_empty() {
            let current = self.pending.unwrap_or_else(|| self.doc.marks_at(self.selected.start));
            self.pending = Some(if current.contains(mark) { current.without(mark) } else { current.with(mark) });
        } else {
            self.doc.toggle_mark(self.selected.clone(), mark);
            cx.emit(EditorEvent::Changed);
        }
        cx.notify();
    }

    pub fn toggle_block(&mut self, kind: BlockKind, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        self.doc.toggle_block(self.selected.clone(), kind);
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    fn cursor(&self) -> usize {
        if self.reversed { self.selected.start } else { self.selected.end }
    }

    fn replace(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let range = range.start.min(self.doc.len())..range.end.min(self.doc.len());
        let range = self.doc.expand_to_atoms(range);
        let room = self.max_len.saturating_sub(self.doc.text().chars().count() - self.doc.text()[range.clone()].chars().count());
        let text: String = text.chars().take(room).collect();
        let marks = self.pending.take().unwrap_or_else(|| {
            if range.is_empty() { self.doc.marks_at(range.start) } else { self.doc.marks_of(range.start) }
        });
        self.doc.replace(range.clone(), &text, marks);
        let caret = range.start + text.len();
        self.selected = caret..caret;
        self.reversed = false;
        self.goal_x = None;
        self.reveal_caret = true;
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    /// `offset`, moved out of any atom it falls inside, to the nearer edge.
    fn snap(&self, offset: usize) -> usize {
        match self.doc.atom_around(offset) {
            Some(atom) if offset - atom.start < atom.end - offset => atom.start,
            Some(atom) => atom.end,
            None => offset,
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.snap(offset);
        self.selected = offset..offset;
        self.reversed = false;
        self.pending = None;
        self.reveal_caret = true;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.snap(offset);
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        self.pending = None;
        self.reveal_caret = true;
        cx.notify();
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        let previous = self.doc.text().grapheme_indices(true).rev().find_map(|(index, _)| (index < offset).then_some(index)).unwrap_or(0);
        self.doc.atom_around(previous).map_or(previous, |atom| atom.start)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        let next = self.doc.text().grapheme_indices(true).find_map(|(index, _)| (index > offset).then_some(index)).unwrap_or(self.doc.len());
        self.doc.atom_around(next).map_or(next, |atom| atom.end)
    }

    fn previous_word(&self, offset: usize) -> usize {
        let previous = self.doc.text().split_word_bound_indices().rev()
            .find(|(index, word)| *index < offset && !word.trim().is_empty())
            .map_or(0, |(index, _)| index);
        self.doc.atom_around(previous).map_or(previous, |atom| atom.start)
    }

    fn next_word(&self, offset: usize) -> usize {
        let next = self.doc.text().split_word_bound_indices()
            .find(|(index, word)| index + word.len() > offset && !word.trim().is_empty())
            .map_or(self.doc.len(), |(index, word)| index + word.len());
        self.doc.atom_around(next).map_or(next, |atom| atom.end)
    }

    /// The offset one visual row above (`-1`) or below (`1`) the caret.
    fn vertical(&mut self, direction: f32) -> usize {
        let Some((layout, _)) = self.layout.clone() else { return self.cursor() };
        let caret = layout.position(self.cursor());
        let x = *self.goal_x.get_or_insert(caret.x);
        let y = caret.y + layout.line_height() * (0.5 + direction);
        if y < Pixels::ZERO {
            return 0;
        }
        if y > layout.size.height {
            return self.doc.len();
        }
        layout.index_at(point(x, y))
    }

    fn line_bounds(&self) -> Range<usize> {
        self.doc.line_range(self.doc.line_index(self.cursor()))
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let target = if self.selected.is_empty() { self.previous_boundary(self.cursor()) } else { self.selected.start };
        self.goal_x = None;
        self.move_to(target, cx);
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let target = if self.selected.is_empty() { self.next_boundary(self.cursor()) } else { self.selected.end };
        self.goal_x = None;
        self.move_to(target, cx);
    }

    fn complete(&mut self, _: &Complete, _: &mut Window, cx: &mut Context<Self>) {
        if self.capture_navigation {
            cx.emit(SuggestionKey::Complete);
        } else {
            cx.propagate();
        }
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if self.capture_navigation {
            cx.emit(SuggestionKey::Navigate(-1));
            return;
        }
        let goal = self.goal_x;
        let target = self.vertical(-1.);
        let keep = self.goal_x.or(goal);
        self.move_to(target, cx);
        self.goal_x = keep;
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if self.capture_navigation {
            cx.emit(SuggestionKey::Navigate(1));
            return;
        }
        let goal = self.goal_x;
        let target = self.vertical(1.);
        let keep = self.goal_x.or(goal);
        self.move_to(target, cx);
        self.goal_x = keep;
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.previous_word(self.cursor()), cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.next_word(self.cursor()), cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(self.previous_boundary(self.cursor()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(self.next_boundary(self.cursor()), cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical(-1.);
        self.select_to(target, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical(1.);
        self.select_to(target, cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_word(self.cursor()), cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_word(self.cursor()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = 0..self.doc.len();
        self.reversed = false;
        self.pending = None;
        cx.notify();
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.line_bounds().start, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.line_bounds().end, cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_bounds().start, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.line_bounds().end, cx);
    }

    fn document_start(&mut self, _: &DocumentStart, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }

    fn document_end(&mut self, _: &DocumentEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.doc.len(), cx);
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let line = self.doc.line_index(self.cursor());
            // Backspace at the start of a list item or quote first turns it back into a paragraph.
            if self.cursor() == self.line_bounds().start && self.doc.kind(line) != BlockKind::Paragraph && !self.disabled {
                self.doc.set_kind(line, BlockKind::Paragraph);
                cx.emit(EditorEvent::Changed);
                cx.notify();
                return;
            }
            let previous = self.previous_boundary(self.cursor());
            self.select_to(previous, cx);
        }
        self.replace(self.selected.clone(), "", cx);
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let next = self.next_boundary(self.cursor());
            self.select_to(next, cx);
        }
        self.replace(self.selected.clone(), "", cx);
    }

    fn delete_word_left(&mut self, _: &DeleteWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let previous = self.previous_word(self.cursor());
            self.select_to(previous, cx);
        }
        self.replace(self.selected.clone(), "", cx);
    }

    fn newline(&mut self, _: &Newline, _: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let line = self.doc.line_index(self.cursor());
        let kind = self.doc.kind(line);
        // A line break in an empty list item or quote ends the list or quote, as in TipTap.
        if self.selected.is_empty() && self.line_bounds().is_empty() && matches!(kind, BlockKind::Bullet | BlockKind::Ordered | BlockKind::Quote) {
            self.doc.set_kind(line, BlockKind::Paragraph);
            cx.notify();
            return;
        }
        let pending = self.pending;
        self.replace(self.selected.clone(), "\n", cx);
        self.pending = pending;
    }

    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        if self.marked.is_none() {
            cx.emit(EditorEvent::Submit);
        }
    }

    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(EditorEvent::Cancel);
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        if item.entries().iter().any(|entry| !matches!(entry, ClipboardEntry::String(_))) {
            cx.emit(EditorEvent::PasteFiles(item));
            return;
        }
        if let Some(text) = item.text() {
            let text: String = text.replace("\r\n", "\n").chars().filter(|ch| *ch == '\n' || !ch.is_control()).collect();
            self.insert_text(&text, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.doc.plain(self.selected.clone())));
        }
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() && !self.disabled {
            cx.write_to_clipboard(ClipboardItem::new_string(self.doc.plain(self.selected.clone())));
            self.replace(self.selected.clone(), "", cx);
        }
    }

    fn toggle_bold(&mut self, _: &ToggleBold, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(Marks::BOLD, cx);
    }

    fn toggle_italic(&mut self, _: &ToggleItalic, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(Marks::ITALIC, cx);
    }

    fn toggle_underline(&mut self, _: &ToggleUnderline, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(Marks::UNDERLINE, cx);
    }

    fn toggle_strike(&mut self, _: &ToggleStrike, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(Marks::STRIKE, cx);
    }

    fn toggle_code(&mut self, _: &ToggleCode, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(Marks::CODE, cx);
    }

    fn index_for_mouse(&self, position: Point<Pixels>) -> usize {
        let Some((layout, bounds)) = &self.layout else { return self.doc.len() };
        layout.index_at(position - bounds.origin)
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        self.selecting = true;
        self.goal_x = None;
        let index = self.index_for_mouse(event.position);
        if event.modifiers.shift {
            self.select_to(index, cx);
        } else if event.click_count == 2 {
            let start = self.previous_word(self.next_boundary(index).min(index + 1));
            let end = self.next_word(start);
            self.selected = start..end;
            self.reversed = false;
            cx.notify();
        } else if event.click_count >= 3 {
            let line = self.doc.line_range(self.doc.line_index(index));
            self.selected = line;
            self.reversed = false;
            cx.notify();
        } else {
            self.move_to(index, cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting && event.pressed_button == Some(MouseButton::Left) {
            self.select_to(self.index_for_mouse(event.position), cx);
        }
    }

    fn context_menu(&self, cx: &mut Context<Self>) -> Menu {
        let selected = !self.selected.is_empty();
        let editable = !self.disabled;
        let (marks, _) = self.active_formats();
        let mut menu = Menu::new()
            .item(MenuItem::new(t("native.richText.editor.cut"), cx.listener(|editor, _, window, cx| editor.cut(&Cut, window, cx))).disabled(!selected || !editable))
            .item(MenuItem::new(t("native.richText.editor.copy"), cx.listener(|editor, _, window, cx| editor.copy(&Copy, window, cx))).icon("copy").disabled(!selected))
            .item(MenuItem::new(t("native.richText.editor.paste"), cx.listener(|editor, _, window, cx| editor.paste(&Paste, window, cx))).disabled(!editable))
            .item(MenuItem::new(t("native.richText.editor.selectAll"), cx.listener(|editor, _, window, cx| editor.select_all(&SelectAll, window, cx))).disabled(self.doc.is_empty()));
        if selected && editable {
            menu = menu.separator();
            for (label, icon, mark) in [
                (t("native.richText.editor.bold"), "bold", Marks::BOLD),
                (t("native.richText.editor.italic"), "italic", Marks::ITALIC),
                (t("native.richText.editor.underline"), "underline", Marks::UNDERLINE),
                (t("native.richText.editor.strikethrough"), "strikethrough", Marks::STRIKE),
                (t("native.richText.editor.inlineCode"), "code", Marks::CODE),
            ] {
                menu = menu.item(MenuItem::new(label, cx.listener(move |editor, _, _, cx| editor.toggle_mark(mark, cx)))
                    .icon(icon).checked(marks.contains(mark)));
            }
            menu = menu.item(MenuItem::new(t("native.richText.editor.clearFormatting"), cx.listener(|editor, _, _, cx| {
                if !editor.disabled {
                    editor.doc.clear_marks(editor.selected.clone());
                    cx.emit(EditorEvent::Changed);
                    cx.notify();
                }
            })));
        }
        menu
    }

    fn utf16_to_offset(&self, utf16: usize) -> usize {
        let mut offset = 0;
        let mut count = 0;
        for ch in self.doc.text().chars() {
            if count >= utf16 {
                break;
            }
            count += ch.len_utf16();
            offset += ch.len_utf8();
        }
        offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        self.doc.text()[..offset.min(self.doc.len())].encode_utf16().count()
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.utf16_to_offset(range.start)..self.utf16_to_offset(range.end)
    }
}

impl EntityInputHandler for RichEditor {
    fn text_for_range(&mut self, range: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let range = self.range_from_utf16(&range);
        actual.replace(self.range_to_utf16(&range));
        Some(self.doc.text()[range].to_owned())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selected), reversed: self.reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        let range = range.map(|range| self.range_from_utf16(&range)).or(self.marked.clone()).unwrap_or(self.selected.clone());
        self.marked = None;
        // Typed line breaks come through actions; anything else here is text.
        let text: String = text.chars().filter(|ch| !ch.is_control()).collect();
        self.replace(range, &text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.map(|range| self.range_from_utf16(&range)).or(self.marked.clone()).unwrap_or(self.selected.clone());
        let pending = self.pending;
        self.replace(range.clone(), text, cx);
        self.pending = pending;
        self.marked = (!text.is_empty()).then(|| range.start..range.start + text.len());
        if let Some(selected) = selected {
            let start = self.offset_to_utf16(range.start);
            let inserted = text.encode_utf16().count();
            self.selected = self.range_from_utf16(&(start + selected.start.min(inserted)..start + selected.end.min(inserted)));
        }
    }

    fn bounds_for_range(&mut self, range: Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let (layout, bounds) = self.layout.as_ref()?;
        let range = self.range_from_utf16(&range);
        let start = layout.position(range.start);
        let end = layout.position(range.end);
        let end = if end.y == start.y { end } else { start };
        Some(Bounds::from_corners(
            bounds.origin + start,
            bounds.origin + end + point(px(1.), layout.line_height()),
        ))
    }

    fn character_index_for_point(&mut self, position: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let index = self.index_for_mouse(position);
        Some(self.offset_to_utf16(index))
    }
}

impl Render for RichEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = div()
            .id("rich-editor")
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .w_full()
            .max_h(self.max_height)
            .when(!self.disabled, |editor| editor.cursor(CursorStyle::IBeam))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::document_start))
            .on_action(cx.listener(Self::document_end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::complete))
            .on_action(cx.listener(Self::toggle_bold))
            .on_action(cx.listener(Self::toggle_italic))
            .on_action(cx.listener(Self::toggle_underline))
            .on_action(cx.listener(Self::toggle_strike))
            .on_action(cx.listener(Self::toggle_code))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(EditorElement { editor: cx.entity() });
        ContextMenu::new("rich-editor-menu").w_full().menu(self.context_menu(cx))
            .on_open(cx.listener(|editor, event: &MouseDownEvent, window, cx| {
                window.focus(&editor.focus_handle, cx);
                let offset = editor.index_for_mouse(event.position);
                if offset < editor.selected.start || offset > editor.selected.end {
                    editor.move_to(offset, cx);
                }
            }))
            .child(editor)
    }
}

struct EditorElement {
    editor: Entity<RichEditor>,
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Option<Rc<Layout>>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let editor = self.editor.read(cx);
        let doc = editor.doc.clone();
        let marked = editor.marked.clone();
        let placeholder = editor.placeholder.clone();
        let style = TextStyle::from_window(window);
        let mut layout_style = Style::default();
        layout_style.size.width = gpui::relative(1.).into();
        let id = window.request_measured_layout(layout_style, move |known, available, window, _| {
            let width = known.width.unwrap_or(match available.width {
                gpui::AvailableSpace::Definite(width) => width,
                _ => px(400.),
            });
            let decorations = Decorations { marked: marked.clone(), placeholder: Some(&placeholder), ..Default::default() };
            Layout::build(&doc, decorations, &style, width, window).size
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let editor = self.editor.read(cx);
        let style = TextStyle::from_window(window);
        let decorations = Decorations { marked: editor.marked.clone(), placeholder: Some(&editor.placeholder), ..Default::default() };
        Some(Rc::new(Layout::build(&editor.doc, decorations, &style, bounds.size.width, window)))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        layout: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(layout) = layout.take() else { return };
        let editor = self.editor.read(cx);
        let focus = editor.focus_handle.clone();
        let focused = focus.is_focused(window);
        let selected = editor.selected.clone();
        let caret = layout.position(editor.cursor());
        let reveal = editor.reveal_caret && focused;
        let show_caret = focused && editor.selected.is_empty() && !editor.disabled;
        let scroll = editor.scroll.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.editor.clone()), cx);
        let selection = if selected.is_empty() { Vec::new() } else { layout.selection_rects(selected) };
        layout.paint(bounds.origin, &selection, theme::primary().opacity(0.28), window, cx);
        if show_caret {
            window.paint_quad(gpui::fill(Bounds::new(bounds.origin + caret, gpui::size(px(1.5), layout.line_height())), theme::primary()));
        }
        if reveal {
            // Keep the caret inside the scrolled viewport.
            let viewport = scroll.bounds();
            let mut offset = scroll.offset();
            let top = bounds.origin.y + caret.y;
            let bottom = top + layout.line_height();
            if top < viewport.top() {
                offset.y += viewport.top() - top;
            } else if bottom > viewport.bottom() {
                offset.y -= bottom - viewport.bottom();
            }
            if offset != scroll.offset() {
                scroll.set_offset(offset);
                window.refresh();
            }
        }
        self.editor.update(cx, |editor, cx| {
            editor.layout = Some((layout, bounds));
            if focused {
                editor.reveal_caret = false;
            }
            if editor.focused != focused {
                editor.focused = focused;
                cx.emit(EditorEvent::Focus);
            }
        });
    }
}
