<script lang="ts">
  import { _ } from "#lib/i18n";
  import type { Snippet } from "svelte";
  import { Bold, ClipboardPaste, Code, Copy, Italic, RemoveFormatting, Scissors, Strikethrough, SquareDashedText, Underline } from "@lucide/svelte";
  import * as ContextMenu from "#lib/components/ui/context-menu/index.js";
  import type { RichEditor } from "#lib/chat/rich-editor";
  import { canPasteFromMenu, runEditAction } from "#lib/chat/editor-clipboard";
  import { desktopPlatform, type EditAction } from "#lib/connection/platform";
  import { openMenuOnSelection } from "#lib/selection-menu";

  /** A right-click menu for a rich editor: clipboard commands, and inline formatting for selected text. */
  let { editor, editable, onerror, children }: {
    editor?: RichEditor;
    editable: boolean;
    /** Reports a clipboard command the browser refused. */
    onerror?: (message: string) => void;
    children: Snippet;
  } = $props();

  const mac = typeof navigator !== "undefined" && (desktopPlatform() === "darwin" || /Mac|iPhone|iPad/.test(navigator.platform));
  const shortcut = (key: string, shift = false) => mac ? `${shift ? "⇧" : ""}⌘${key}` : `Ctrl+${shift ? "Shift+" : ""}${key}`;
  const marks = [
    { mark: "bold", label: "chat.formatting.bold", icon: Bold, keys: shortcut("B"), toggle: (draft: RichEditor) => draft.chain().focus().toggleBold().run() },
    { mark: "italic", label: "chat.formatting.italic", icon: Italic, keys: shortcut("I"), toggle: (draft: RichEditor) => draft.chain().focus().toggleItalic().run() },
    { mark: "underline", label: "chat.formatting.underline", icon: Underline, keys: shortcut("U"), toggle: (draft: RichEditor) => draft.chain().focus().toggleUnderline().run() },
    { mark: "strike", label: "chat.formatting.strikethrough", icon: Strikethrough, keys: shortcut("S", true), toggle: (draft: RichEditor) => draft.chain().focus().toggleStrike().run() },
    { mark: "code", label: "chat.formatting.inlineCode", icon: Code, keys: shortcut("E"), toggle: (draft: RichEditor) => draft.chain().focus().toggleCode().run() },
  ];

  /** The editor's state when the menu opened, so items do not change while the menu is shown. */
  let opened = $state({ selected: false, active: new Set<string>() });
  /** The chosen item, run once the menu has closed and the editor has focus and its selection back. */
  let pending: ((draft: RichEditor) => void) | undefined;
  let trigger = $state<HTMLElement | null>(null);
  let menu = $state<HTMLElement | null>(null);

  function open(next: boolean) {
    if (!next || !editor) return;
    // The page's selection, since the editor may not have caught up with a caret the right-click just placed.
    const selection = window.getSelection();
    const selected = Boolean(selection && !selection.isCollapsed && editor.view.dom.contains(selection.anchorNode));
    opened = { selected, active: new Set(marks.filter(({ mark }) => editor!.isActive(mark)).map(({ mark }) => mark)) };
  }

  function choose(action: (draft: RichEditor) => void) {
    pending = action;
  }

  function clipboard(action: EditAction) {
    choose((draft) => {
      void runEditAction(action, draft.view.dom).then((done) => {
        if (!done && action === "paste") onerror?.($_("chat.editMenu.pasteBlocked", { shortcut: shortcut("V") }));
      });
    });
  }

  /** Gives focus back to the editor rather than its wrapper, and runs the chosen item there. */
  function closed(event: Event) {
    const action = pending;
    pending = undefined;
    if (!editor) return;
    // Clicking something else while the menu was open moved focus there; leave it.
    const active = document.activeElement;
    if (!action && active && active !== document.body && !menu?.contains(active) && !trigger?.contains(active)) return;
    event.preventDefault();
    // Focused now rather than on the next frame, as TipTap's focus command does: native paste goes to the focused field.
    editor.view.focus();
    action?.(editor);
  }

  /** Touch keeps the platform's own long-press selection and menu. */
  function touch(event: Event) {
    return "pointerType" in event && event.pointerType === "touch";
  }
</script>

<ContextMenu.Root onOpenChange={open}>
  <ContextMenu.Trigger disabled={!editor}>
    {#snippet child({ props })}
      <div {...props} bind:this={trigger} class="editor-menu-trigger" onpointerdown={undefined} onpointermove={undefined}
        onpointerup={openMenuOnSelection} onpointercancel={undefined}
        oncontextmenu={(event: MouseEvent) => { if (!touch(event)) (props.oncontextmenu as (event: MouseEvent) => void)?.(event); }}>
        {@render children()}
      </div>
    {/snippet}
  </ContextMenu.Trigger>
  <!-- The composer sits at the foot of the window, so the menu opens upwards from the pointer. -->
  <ContextMenu.Content bind:ref={menu} class="min-w-48" side="top" align="start" onCloseAutoFocus={closed}>
    <ContextMenu.Item disabled={!editable || !opened.selected} onSelect={() => clipboard("cut")}>
      <Scissors />{$_("chat.editMenu.cut")}<ContextMenu.Shortcut>{shortcut("X")}</ContextMenu.Shortcut>
    </ContextMenu.Item>
    <ContextMenu.Item disabled={!opened.selected} onSelect={() => clipboard("copy")}>
      <Copy />{$_("chat.editMenu.copy")}<ContextMenu.Shortcut>{shortcut("C")}</ContextMenu.Shortcut>
    </ContextMenu.Item>
    <ContextMenu.Item disabled={!editable || !canPasteFromMenu()} onSelect={() => clipboard("paste")}>
      <ClipboardPaste />{$_("chat.editMenu.paste")}<ContextMenu.Shortcut>{shortcut("V")}</ContextMenu.Shortcut>
    </ContextMenu.Item>
    <ContextMenu.Item onSelect={() => choose((draft) => draft.commands.selectAll())}>
      <SquareDashedText />{$_("chat.editMenu.selectAll")}<ContextMenu.Shortcut>{shortcut("A")}</ContextMenu.Shortcut>
    </ContextMenu.Item>
    {#if editable && opened.selected}
      <ContextMenu.Separator />
      {#each marks as format (format.mark)}
        <ContextMenu.CheckboxItem checked={opened.active.has(format.mark)} closeOnSelect onCheckedChange={() => choose(format.toggle)}>
          <format.icon />{$_(format.label)}<ContextMenu.Shortcut>{format.keys}</ContextMenu.Shortcut>
        </ContextMenu.CheckboxItem>
      {/each}
      <ContextMenu.Item onSelect={() => choose((draft) => draft.chain().focus().unsetAllMarks().run())}>
        <RemoveFormatting />{$_("chat.formatting.clear")}
      </ContextMenu.Item>
    {/if}
  </ContextMenu.Content>
</ContextMenu.Root>

<style>
  /* The editor stays selectable: the menu replaces the browser's own, not text selection. */
  .editor-menu-trigger { user-select: text; }
</style>
