import type { JSONContent } from "@tiptap/core";
import type { TipexEditor } from "@friendofsvelte/tipex";

export type RichEditor = NonNullable<TipexEditor>;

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
