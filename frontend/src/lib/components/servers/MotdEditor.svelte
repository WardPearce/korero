<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Smile } from "@lucide/svelte";
  import type { TipexEditor } from "@friendofsvelte/tipex";
  import { untrack } from "svelte";
  import { buttonVariants } from "#lib/components/ui/button/index.js";
  import EmojiPicker from "#lib/components/EmojiPicker.svelte";
  import RichTextEditor from "#lib/components/chat/RichTextEditor.svelte";
  import TimestampPicker from "#lib/components/chat/TimestampPicker.svelte";
  import { sanitizeChatHtml } from "#lib/chat/rich-chat";
  import { editorCharBefore, editorText, formattedHtml, paddedTimestamp, plainDocument, type RichEditor } from "#lib/chat/rich-editor";

  /** Edits the message of the day with the chat composer's formatting, emoji and timestamp tools. */
  let { text = $bindable(""), html = $bindable(""), id, label, disabled = false,
    placeholder }: {
    /** Plain text of the message, one line per block. */
    text?: string;
    /** Sanitized chat markup, or an empty string when the message has no formatting. */
    html?: string;
    id?: string;
    label?: string;
    disabled?: boolean;
    placeholder?: string;
  } = $props();

  let editor = $state.raw<TipexEditor>();
  let pickerOpen = $state(false);
  /** The last value this editor produced, so outside changes (loading, saving) can be told apart and loaded. */
  let produced: { text: string; html: string } | undefined;

  $effect(() => {
    const draft = editor;
    const next = { text, html };
    if (!draft) return;
    untrack(() => {
      if (produced && produced.text === next.text && produced.html === next.html) return;
      produced = next;
      draft.commands.setContent(next.html || plainDocument(next.text), { emitUpdate: false });
    });
  });

  function update(draft: RichEditor) {
    const nextText = editorText(draft);
    const nextHtml = nextText.trim() ? sanitizeChatHtml(formattedHtml(draft) ?? "") : "";
    produced = { text: nextText, html: nextHtml };
    text = nextText;
    html = nextHtml;
  }

  function insertText(value: string) {
    if (disabled || !editor) return;
    editor.chain().focus().insertContent({ type: "text", text: value }).run();
  }

  function insertEmoji(emoji: string) {
    pickerOpen = false;
    insertText(emoji);
  }

  function insertTimestamp(token: string) {
    if (editor) insertText(paddedTimestamp(token, editorCharBefore(editor)));
  }
</script>

{#snippet actions()}
  <EmojiPicker bind:open={pickerOpen} {disabled} onpick={insertEmoji}
    triggerClass={buttonVariants({ variant: "outline", size: "icon", class: "icon-button" })}>
    <Smile size={17} />
  </EmojiPicker>
  <TimestampPicker {disabled} oninsert={insertTimestamp}
    triggerClass={buttonVariants({ variant: "outline", size: "icon", class: "icon-button" })} />
{/snippet}

<RichTextEditor bind:editor {id} label={label ?? $_("server.motd.label")} placeholder={() => placeholder ?? $_("server.motd.placeholder")} editable={!disabled} onupdate={update} {actions} />
