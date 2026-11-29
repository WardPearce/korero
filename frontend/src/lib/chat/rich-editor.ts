import type { JSONContent } from "@tiptap/core";
import type { TipexEditor } from "@friendofsvelte/tipex";
import { Placeholder } from "@tiptap/extensions";
import StarterKit from "@tiptap/starter-kit";
import { Bold, Code, Italic, List, ListOrdered, Quote, SquareCode, Strikethrough, Underline } from "@lucide/svelte";

export type RichEditor = NonNullable<TipexEditor>;

/** The editor extensions shared by every chat-markup field; `placeholder` is read on each render. */
export function richEditorExtensions(placeholder: () => string) {
  return [
    StarterKit.configure({ heading: false, horizontalRule: false, trailingNode: false,
      link: { openOnClick: false, defaultProtocol: "https" } }),
    Placeholder.configure({ placeholder, showOnlyWhenEditable: false }),
  ];
}

export const richFormatting = [
  { label: "Bold", icon: Bold, mark: "bold", apply: (draft: RichEditor) => draft.chain().focus().toggleBold().run() },
  { label: "Italic", icon: Italic, mark: "italic", apply: (draft: RichEditor) => draft.chain().focus().toggleItalic().run() },
  { label: "Underline", icon: Underline, mark: "underline", apply: (draft: RichEditor) => draft.chain().focus().toggleUnderline().run() },
  { label: "Strikethrough", icon: Strikethrough, mark: "strike", apply: (draft: RichEditor) => draft.chain().focus().toggleStrike().run() },
  { label: "Inline code", icon: Code, mark: "code", apply: (draft: RichEditor) => draft.chain().focus().toggleCode().run() },
  { label: "Code block", icon: SquareCode, mark: "codeBlock", apply: (draft: RichEditor) => draft.chain().focus().toggleCodeBlock().run() },
  { label: "Quote", icon: Quote, mark: "blockquote", apply: (draft: RichEditor) => draft.chain().focus().toggleBlockquote().run() },
  { label: "Bulleted list", icon: List, mark: "bulletList", apply: (draft: RichEditor) => draft.chain().focus().toggleBulletList().run() },
  { label: "Numbered list", icon: ListOrdered, mark: "orderedList", apply: (draft: RichEditor) => draft.chain().focus().toggleOrderedList().run() },
];

/** A document of plain paragraphs, one per line of `text`. */
export function plainDocument(text: string): JSONContent {
  return { type: "doc", content: text.split("\n").map((line) => ({ type: "paragraph", ...(line ? { content: [{ type: "text", text: line }] } : {}) })) };
}

/** The draft as plain text, with one line per block. */
export function editorText(draft: RichEditor) {
  return draft.getText({ blockSeparator: "\n" });
}

/** The draft's HTML, or undefined when it is only plain paragraphs. */
export function formattedHtml(draft: RichEditor) {
  let formatted = false;
  draft.state.doc.descendants((node) => {
    if (node.marks.length || (!node.isText && node.type.name !== "paragraph" && node.type.name !== "hardBreak")) formatted = true;
    return !formatted;
  });
  return formatted ? draft.getHTML() : undefined;
}

/** Pads a timestamp token with spaces so it never merges into the character before it. */
export function paddedTimestamp(token: string, before: string) {
  return `${before && !/\s/.test(before) ? " " : ""}${token} `;
}

/** The character just before the editor's caret. */
export function editorCharBefore(draft: RichEditor) {
  const { from } = draft.state.selection;
  return draft.state.doc.textBetween(Math.max(0, from - 1), from);
}
