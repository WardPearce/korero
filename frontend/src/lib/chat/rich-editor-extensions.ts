import { Placeholder } from "@tiptap/extensions";
import StarterKit from "@tiptap/starter-kit";
import { Bold, Code, Italic, List, ListOrdered, Quote, SquareCode, Strikethrough, Underline } from "@lucide/svelte";

import type { RichEditor } from "./rich-editor";

/** The editor extensions shared by every chat-markup field; `placeholder` is read on each render. */
export function richEditorExtensions(placeholder: () => string) {
  return [
    StarterKit.configure({ heading: false, horizontalRule: false, trailingNode: false,
      link: { openOnClick: false, defaultProtocol: "https" } }),
    Placeholder.configure({ placeholder, showOnlyWhenEditable: false }),
  ];
}

export const richFormatting = [
  { label: "chat.formatting.bold", icon: Bold, mark: "bold", apply: (draft: RichEditor) => draft.chain().focus().toggleBold().run() },
  { label: "chat.formatting.italic", icon: Italic, mark: "italic", apply: (draft: RichEditor) => draft.chain().focus().toggleItalic().run() },
  { label: "chat.formatting.underline", icon: Underline, mark: "underline", apply: (draft: RichEditor) => draft.chain().focus().toggleUnderline().run() },
  { label: "chat.formatting.strikethrough", icon: Strikethrough, mark: "strike", apply: (draft: RichEditor) => draft.chain().focus().toggleStrike().run() },
  { label: "chat.formatting.inlineCode", icon: Code, mark: "code", apply: (draft: RichEditor) => draft.chain().focus().toggleCode().run() },
  { label: "chat.formatting.codeBlock", icon: SquareCode, mark: "codeBlock", apply: (draft: RichEditor) => draft.chain().focus().toggleCodeBlock().run() },
  { label: "chat.formatting.quote", icon: Quote, mark: "blockquote", apply: (draft: RichEditor) => draft.chain().focus().toggleBlockquote().run() },
  { label: "chat.formatting.bulletedList", icon: List, mark: "bulletList", apply: (draft: RichEditor) => draft.chain().focus().toggleBulletList().run() },
  { label: "chat.formatting.numberedList", icon: ListOrdered, mark: "orderedList", apply: (draft: RichEditor) => draft.chain().focus().toggleOrderedList().run() },
];
