<script lang="ts">
  import { _ } from "#lib/i18n";
  import type { Snippet } from "svelte";
  import { onDestroy, untrack } from "svelte";
  import type { AnyExtension } from "@tiptap/core";
  import type { EditorView } from "@tiptap/pm/view";
  import { Tipex, type TipexEditor } from "@friendofsvelte/tipex";
  import IconButton from "#lib/components/IconButton.svelte";
  import EditorContextMenu from "#lib/components/chat/EditorContextMenu.svelte";
  import { sanitizeChatHtml } from "#lib/chat/rich-chat";
  import type { RichEditor } from "#lib/chat/rich-editor";
  import { richEditorExtensions, richFormatting } from "#lib/chat/rich-editor-extensions";

  /** The chat-markup editor surface: TipTap with the formatting toolbar, plus caller actions beside it. */
  let { editor = $bindable(), label, placeholder, editable = true, extensions = [], id, onkeydown, oncreate, onupdate, onselection, onerror, actions }: {
    editor?: TipexEditor;
    /** Accessible name of the text box. */
    label: string;
    placeholder: () => string;
    editable?: boolean;
    /** Extensions added to the shared chat set. */
    extensions?: AnyExtension[];
    /** Set on the text box, so a `<label for>` can name it. */
    id?: string;
    /** Return true when the key was handled. */
    onkeydown?: (draft: RichEditor, view: EditorView, event: KeyboardEvent) => boolean;
    oncreate?: (draft: RichEditor) => void;
    onupdate?: (draft: RichEditor) => void;
    onselection?: (draft: RichEditor) => void;
    /** Reports a problem the editor's own menu ran into, such as a refused paste. */
    onerror?: (message: string) => void;
    actions?: Snippet;
  } = $props();

  // Read once: TipTap takes its extensions when the editor is created.
  const allExtensions = untrack(() => [...richEditorExtensions(() => placeholder()), ...extensions]);

  $effect(() => {
    if (editor && editor.isEditable !== editable) editor.setEditable(editable, false);
  });

  onDestroy(() => {
    const draft = editor;
    // TipTap can emit a final transaction during destruction.
    queueMicrotask(() => draft?.destroy());
  });

  function configure({ editor: draft }: { editor: RichEditor }) {
    draft.on("selectionUpdate", () => onselection?.(draft));
    draft.setOptions({ editorProps: {
      attributes: { "aria-label": label, "aria-multiline": "true", role: "textbox", ...(id ? { id } : {}) },
      transformPastedHTML: sanitizeChatHtml,
      handleKeyDown: (view, event) => onkeydown?.(draft, view, event) ?? false,
    } });
    oncreate?.(draft);
  }
</script>

<div class="rich-editor">
  <!-- TipTap can emit a blur transaction while Svelte is removing a focused editor. -->
  <EditorContextMenu {editor} {editable} {onerror}>
    <Tipex extensions={allExtensions} autofocus={false} focal={false} controlComponent={null}
      bind:tipex={() => editor, (draft) => untrack(() => { editor = draft; })}
      oncreate={configure} onupdate={({ editor: draft }) => onupdate?.(draft)} />
  </EditorContextMenu>
  <div class="editor-footer">
    <div class="formatting" role="group" aria-label={$_("chat.formatting.label")}>
      {#each richFormatting as format (format.mark)}
        <IconButton label={$_(format.label)} active={editor?.isActive(format.mark) ?? false} disabled={!editable || !editor}
          onclick={() => { if (editor) format.apply(editor); }}><format.icon size={15} /></IconButton>
      {/each}
    </div>
    {#if actions}<div class="editor-actions">{@render actions()}</div>{/if}
  </div>
</div>

<style>
  .rich-editor { border: 1px solid var(--border); border-radius: var(--radius); background: var(--background); }
  .rich-editor:focus-within { border-color: var(--input); }
  .rich-editor :global(.tiptap) { min-height: 2.6rem; max-height: min(12rem, 30dvh); overflow-y: auto; overflow-wrap: anywhere; white-space: pre-wrap; padding: .55rem .7rem; outline: none; }
  .rich-editor :global(.tiptap .is-editor-empty:first-child::before) { content: attr(data-placeholder); color: var(--muted-foreground); float: left; height: 0; pointer-events: none; }
  .rich-editor :global(.tiptap ul), .rich-editor :global(.tiptap ol) { padding-inline-start: 1.45em; }
  .rich-editor :global(.tiptap ul) { list-style: disc; }
  .rich-editor :global(.tiptap ol) { list-style: decimal; }
  .rich-editor :global(.tiptap a) { color: var(--primary); text-decoration: underline; }
  .rich-editor :global(.tiptap blockquote) { border-inline-start: 2px solid var(--border); padding-inline-start: .65em; }
  .rich-editor :global(.tiptap pre), .rich-editor :global(.tiptap code) { background: var(--muted); border-radius: var(--radius-sm); }
  .rich-editor :global(.tiptap pre) { overflow-x: auto; padding: .4rem .55rem; }
  .rich-editor :global(.tiptap [data-mention]) { padding: 0 .2em; border-radius: var(--radius-sm); background: color-mix(in srgb, var(--primary) 18%, transparent); color: var(--primary); font-weight: 600; }
  .editor-footer { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .2rem .5rem; padding: .25rem; border-top: 1px solid var(--border); }
  .formatting, .editor-actions { display: flex; align-items: center; gap: .25rem; }
  .formatting { flex-wrap: wrap; }
  .editor-actions { margin-inline-start: auto; }
  .formatting :global(.icon-button) { width: 1.8rem; height: 1.8rem; border-color: transparent; background: transparent; }
  .formatting :global(.icon-button:hover) { background: var(--control-hover); }
  .formatting :global(.icon-button[aria-pressed="true"]) { background: var(--control-selected); color: var(--primary); }
  /* Phones keep formatting and actions on one row; the formatting buttons scroll sideways, fading out at the edge. */
  @media (max-width: 760px) {
    .editor-footer { flex-wrap: nowrap; }
    .formatting {
      flex: 1 1 auto;
      flex-wrap: nowrap;
      min-width: 0;
      overflow-x: auto;
      scrollbar-width: none;
      mask-image: linear-gradient(to left, transparent, #000 1.25rem);
    }
    .formatting::-webkit-scrollbar { display: none; }
    .formatting :global(.icon-button) { flex: none; }
    .editor-actions { flex: none; }
  }
</style>
