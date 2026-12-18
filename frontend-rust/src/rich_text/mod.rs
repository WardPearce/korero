//! Chat formatting: the composer's document model, its HTML form, the editor, and the
//! read-only view messages use.

pub mod doc;
pub mod editor;
pub mod html;
mod layout;
pub mod timestamps;
pub mod view;

#[cfg(test)]
mod tests;

pub use doc::{Atom, BlockKind, Marks, MentionKind, RichDoc, EMOJI_PLACEHOLDER};
pub use editor::{EditorEvent, RichEditor, SuggestionKey};
