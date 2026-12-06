<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { _ } from "#lib/i18n";
  import { AtSign, Check, CornerUpLeft, Paperclip, Pencil, Send, Smile, Users, X } from "@lucide/svelte";
  import type { TipexEditor } from "@friendofsvelte/tipex";
  import { tick, untrack } from "svelte";
  import type { JSONContent } from "@tiptap/core";
  import { buttonVariants, Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import EmojiPicker from "#lib/components/EmojiPicker.svelte";
  import TimestampPicker from "#lib/components/chat/TimestampPicker.svelte";
  import IconButton from "#lib/components/IconButton.svelte";
  import DraftAttachments from "#lib/components/chat/DraftAttachments.svelte";
  import StickerPicker from "#lib/components/chat/StickerPicker.svelte";
  import VoiceMemoButton from "#lib/components/chat/VoiceMemoButton.svelte";
  import { memoClock } from "#lib/media/voice-memo";
  import { customEmojiNodeName, replaceTypedShortcodes } from "#lib/chat/custom-emojis";
  import type { CustomEmoji } from "korero-chat/source";
  import { uploadAttachments } from "#lib/chat/chat-attachments";
  import { maxAttachmentsPerMessage, messageFrom } from "#lib/connection/client";
  import { maxChatHtmlLength, maxChatTextLength, sanitizeChatHtml } from "#lib/chat/rich-chat";
  import { editorCharBefore, editorText, formattedHtml, paddedTimestamp, plainDocument, type RichEditor } from "#lib/chat/rich-editor";
  import { collectMentions, mentionCandidates, mentionQuery, parseMention, type MentionCandidate, type MessageMentions } from "#lib/chat/mentions";
  import { shouldPing } from "#lib/chat/typing";
  import { getWorkspace } from "#lib/workspace";

  type DirectComposer = {
    busy: boolean;
    maxBytes: number;
    maxAttachmentBytes?: number;
    origin?: string;
    /** Whether files can be attached; they are encrypted before they leave the device. */
    canAttach: boolean;
    send: (text: string, html?: string, stickerId?: string, files?: File[]) => Promise<boolean>;
  };
  type ReplyDraft = { id: string; name: string; text: string };
  /** A sent message loaded into the composer. `attachment` allows saving it with no text. */
  type EditDraft = { id: string; text: string; html?: string; attachment?: boolean };
  let { channelId, channelName, direct, enabled, disabledHint, replyTo, oncancelreply,
    editing, oncanceledit, onsaveedit, ontyping, autofocus = true }: {
    enabled: boolean;
    /** Placeholder shown while sending is unavailable. */
    disabledHint?: string;
    /** The channel message this draft answers. */
    replyTo?: ReplyDraft;
    oncancelreply?: () => void;
    /** The message being edited; while set, submitting saves the edit instead of sending. */
    editing?: EditDraft;
    oncanceledit?: () => void;
    /** Saves the edit; resolves true when it was saved. */
    onsaveedit?: (text: string, html?: string, mentions?: MessageMentions) => Promise<boolean>;
    /** Called as the person writes a new message, for typing indicators; the caller throttles it. */
    ontyping?: () => void;
    /** Whether the composer takes focus when it first becomes usable; false when the view opens at another element. */
    autofocus?: boolean;
  } & (
    { channelId: string; channelName: string; direct?: never } |
    { channelId?: never; channelName?: never; direct: DirectComposer }
  ) = $props();
  const workspace = getWorkspace();
  const composerOrigin = $derived(direct?.origin ?? workspace.serverOrigin);
  const attachmentLimit = $derived(direct?.maxAttachmentBytes ?? workspace.maxAttachmentBytes);
  const customEmojis = $derived(direct?.origin ? workspace.customEmojisFor(direct.origin) : workspace.customEmojis);
  let message = $state("");
  let editor = $state.raw<TipexEditor>();
  let files = $state.raw<File[]>([]);
  let field = $state<HTMLInputElement | null>(null);
  let fileInput = $state<HTMLInputElement>();
  let pickerOpen = $state(false);
  let draftError = $state("");
  /** Set while a voice memo is being recorded. */
  let voiceRecording = $state<{ elapsedMs: number } | null>(null);
  const channel = $derived(direct ? undefined : workspace.view.snapshot?.channels.find(({ id }) => id === channelId));
  const attaching = $derived(attachmentLimit > 0 && (direct ? direct.canAttach
    : (channel?.canAttachFiles ?? workspace.view.snapshot?.canAttachFiles) !== false));
  const busy = $derived(direct ? direct.busy : Boolean(workspace.pending));
  const rich = $derived(Boolean(direct) || workspace.richChat);
  const label = $derived(direct ? $_("chat.composer.encrypted") : $_("chat.composer.channel"));
  const sendLabel = $derived(editing ? $_("chat.composer.saveEdit") : direct ? $_("chat.composer.sendDirect") : $_("chat.composer.send"));
  const placeholder = $derived(direct ? $_("chat.composer.directPlaceholder")
    : enabled ? $_("chat.composer.placeholder", { name: channelName }) : disabledHint ?? $_("chat.composer.joinChannel"));
  const textLimit = $derived(direct?.maxBytes ?? maxChatTextLength);
  const draftTooLong = $derived(message.length > textLimit);
  // An `@` query at the caret: `from`/`to` span the `@` and the typed text, in editor positions or input offsets.
  let mention = $state<{ query: string; from: number; to: number } | null>(null);
  let activeCandidate = $state(0);
  /** Mentions inserted into the plain-text input, kept while their `@label` is still in the text. */
  let plainMentions: MentionCandidate[] = [];
  const candidates = $derived(!direct && mention && enabled && !busy
    ? mentionCandidates(workspace.view.snapshot, workspace.view.messages.filter((entry) => entry.channelId === channelId), mention.query) : []);
  const selectedCandidate = $derived(activeCandidate < candidates.length ? activeCandidate : 0);
  type Editor = RichEditor;

  /** The unsent draft set aside while a message is being edited, restored afterwards. */
  let setAside: { content: JSONContent | string; mentions: MentionCandidate[]; files: File[] } | undefined;
  let loadedEdit: string | undefined;
  let form = $state<HTMLFormElement | null>(null);
  /** True once the composer has taken focus by itself, so tabbing away is not undone. */
  let autoFocused = false;
  /** Set while a send disables the composer, so focus is restored when it is usable again. */
  let refocus = false;
  /** Set while `fill` replaces the draft, so the editor update it causes is not taken as typing. */
  let filling = false;

  $effect(() => {
    const target = editing;
    const draft = editor;
    if (rich && !draft) return;
    untrack(() => {
      if (target?.id === loadedEdit) return;
      if (target) {
        if (loadedEdit === undefined) setAside = { content: draft ? draft.getJSON() : message, mentions: plainMentions, files };
        loadedEdit = target.id;
        fill(draft ? target.html ?? plainDocument(target.text) : target.text, []);
        files = [];
      } else {
        loadedEdit = undefined;
        const previous = setAside;
        setAside = undefined;
        fill(previous?.content ?? "", previous?.mentions ?? []);
        files = previous?.files ?? [];
      }
      mention = null;
      draftError = "";
      void tick().then(focusComposer);
    });
  });

  $effect(() => {
    // Take focus when the composer first becomes usable, and give it back after a send disabled it.
    const ready = enabled && !busy && Boolean(editor ?? field);
    if (!ready) return;
    if (!autoFocused) {
      autoFocused = true;
      if (autofocus) void tick().then(() => { if (enabled && !busy && autofocus) focusComposer(); });
      return;
    }
    if (!refocus) return;
    refocus = false;
    void tick().then(() => {
      if (!enabled || busy) return;
      // Do not take focus away from something the person moved on to while sending.
      const active = document.activeElement;
      if (active && active !== document.body && !form?.contains(active)) return;
      focusComposer();
    });
  });

  /** Replaces the draft: editor JSON or HTML in the rich editor, plain text in the input. */
  function fill(content: JSONContent | string, mentions: MentionCandidate[]) {
    if (editor) {
      filling = true;
      try { editor.commands.setContent(content); } finally { filling = false; }
      message = editorText(editor);
    } else {
      message = typeof content === "string" ? content : "";
    }
    plainMentions = mentions;
  }

  function focusComposer() {
    if (editor) { editor.commands.focus("end"); return; }
    field?.focus();
    field?.setSelectionRange(message.length, message.length);
  }

  function trackEditorMention(draft: Editor) {
    const { selection } = draft.state;
    if (direct || !selection.empty) { mention = null; return; }
    const caret = selection.$from;
    const query = mentionQuery(caret.parent.textBetween(0, caret.parentOffset, undefined, "\ufffc"));
    if (query !== mention?.query) activeCandidate = 0;
    mention = query === undefined ? null : { query, from: selection.from - query.length - 1, to: selection.from };
  }

  /** Announces typing for drafts the person writes, not for edits or a draft cleared after sending. */
  function draftChanged() {
    if (enabled && !filling && shouldPing(message, Boolean(editing))) ontyping?.();
  }

  function trackInputMention() {
    const caret = field?.selectionStart ?? message.length;
    const query = direct ? undefined : mentionQuery(message.slice(0, caret));
    if (query !== mention?.query) activeCandidate = 0;
    mention = query === undefined ? null : { query, from: caret - query.length - 1, to: caret };
  }

  async function pickMention(candidate: MentionCandidate) {
    const range = mention;
    mention = null;
    if (!range) return;
    if (editor) {
      editor.chain().focus().insertContentAt({ from: range.from, to: range.to }, [
        { type: "mention", attrs: { mention: `${candidate.kind}:${candidate.target}`, label: candidate.label } },
        { type: "text", text: " " },
      ]).run();
      return;
    }
    const inserted = `@${candidate.label} `;
    const next = message.slice(0, range.from) + inserted + message.slice(range.to);
    if (next.length > maxChatTextLength) return;
    message = next;
    plainMentions = [...plainMentions, candidate];
    await tick();
    field?.focus();
    field?.setSelectionRange(range.from + inserted.length, range.from + inserted.length);
  }

  /** Inserts a mention at the caret, as when someone's name in the chat is clicked. */
  export async function insertMention(candidate: MentionCandidate) {
    if (direct || !enabled || busy) return;
    mention = null;
    if (editor) {
      const { from } = editor.state.selection;
      const before = from > 1 ? editor.state.doc.textBetween(from - 1, from, undefined, "\ufffc") : "";
      editor.chain().focus().insertContent([
        ...(before && !/\s/.test(before) ? [{ type: "text", text: " " }] : []),
        { type: "mention", attrs: { mention: `${candidate.kind}:${candidate.target}`, label: candidate.label } },
        { type: "text", text: " " },
      ]).run();
      return;
    }
    const start = field?.selectionStart ?? message.length;
    const before = message.slice(0, start);
    await insertText(`${before && !/\s$/.test(before) ? " " : ""}@${candidate.label} `);
    plainMentions = [...plainMentions, candidate];
  }

  /** Handles suggestion navigation; returns true when the key was used. */
  function mentionKeys(event: KeyboardEvent) {
    if (event.key === "Escape" && !candidates.length && (editing || replyTo)) {
      if (editing) oncanceledit?.();
      else oncancelreply?.();
      return true;
    }
    if (!candidates.length) return false;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const step = event.key === "ArrowDown" ? 1 : -1;
      activeCandidate = (selectedCandidate + step + candidates.length) % candidates.length;
      return true;
    }
    if ((event.key === "Enter" || event.key === "Tab") && !event.shiftKey && !event.isComposing) {
      void pickMention(candidates[selectedCandidate]!);
      return true;
    }
    if (event.key === "Escape") {
      mention = null;
      return true;
    }
    return false;
  }

  function draftMentions() {
    if (editor) {
      const picked: { kind: "account" | "role"; target: string }[] = [];
      editor.state.doc.descendants((node) => {
        const parsed = node.type.name === "mention" ? parseMention(node.attrs.mention as string) : undefined;
        if (parsed) picked.push(parsed);
      });
      return collectMentions(picked);
    }
    return collectMentions(plainMentions.filter(({ label }) => message.includes(`@${label}`)));
  }

  function editorKeys(draft: Editor, view: Editor["view"], event: KeyboardEvent) {
    if (draft.isEditable && mentionKeys(event)) { event.preventDefault(); return true; }
    if (!draft.isEditable || event.key !== "Enter" || event.isComposing || view.composing || event.keyCode === 229 || event.shiftKey || event.altKey) return false;
    if (!direct && !event.ctrlKey && !event.metaKey && (draft.isActive("listItem") || draft.isActive("codeBlock"))) return false;
    view.dom.closest("form")?.requestSubmit();
    return true;
  }

  /** Adds files to the draft, up to the per-message limit; reports files that are skipped. */
  /** Shows a problem with the draft: under the editor in a direct conversation, which has no channel notice. */
  function reportDraft(problem: string) {
    if (direct) draftError = problem;
    else workspace.actionError = problem;
  }

  function attachFiles(picked: Iterable<File>) {
    const next = [...picked];
    if (!next.length || !enabled || !attaching || busy) return;
    reportDraft("");
    const valid = next.filter(validAttachment);
    const room = maxAttachmentsPerMessage - files.length;
    if (valid.length > room) reportDraft($_("chat.composer.tooManyFiles", { count: maxAttachmentsPerMessage }));
    if (room > 0 && valid.length) files = [...files, ...valid.slice(0, room)];
  }

  function validAttachment(attachment: File) {
    if (!attachment.size || attachment.size > attachmentLimit) {
      reportDraft($_("chat.composer.fileSize", { size: attachmentLimit / 1048576 }));
      return false;
    }
    return true;
  }

  /** Whether files dropped on the chat pane can join this draft now. */
  export function acceptsFiles() {
    return !editing && enabled && attaching && !busy && files.length < maxAttachmentsPerMessage;
  }

  /** Adds files dropped on the chat pane to the draft. */
  export function dropFiles(dropped: Iterable<File>) {
    if (!acceptsFiles()) return;
    attachFiles(dropped);
    focusComposer();
  }

  /** Pasted files, such as a copied screenshot, join the draft instead of the text. */
  function pasteFiles(event: ClipboardEvent) {
    if (editing || !attaching || !event.clipboardData?.files.length) return;
    // Caught on the way down so the editor does not also paste the clipboard's text or markup.
    event.preventDefault();
    event.stopPropagation();
    attachFiles(event.clipboardData.files);
  }

  async function insertText(text: string) {
    if (!enabled || busy) return;
    if (editor) {
      editor.chain().focus().insertContent({ type: "text", text }).run();
      return;
    }
    const start = field?.selectionStart ?? message.length;
    const end = field?.selectionEnd ?? start;
    const next = message.slice(0, start) + text + message.slice(end);
    if (next.length > maxChatTextLength) return;
    message = next;
    await tick();
    field?.focus();
    field?.setSelectionRange(start + text.length, start + text.length);
  }

  async function insertEmoji(emoji: string) {
    pickerOpen = false;
    await insertText(emoji);
  }

  /** A server emoji goes in as an image node in the rich editor, or as its `:name:` shortcode in plain text. */
  async function insertCustomEmoji(emoji: CustomEmoji) {
    pickerOpen = false;
    if (!enabled || busy) return;
    if (!editor) {
      await insertText(`:${emoji.name}:`);
      return;
    }
    editor.chain().focus().insertContent({ type: customEmojiNodeName, attrs: { id: emoji.id, name: emoji.name } }).run();
  }

  async function loadRichEditor() {
    const [{ default: RichTextEditor }, { MentionNode }, { CustomEmojiNode }] = await Promise.all([
      import("./RichTextEditor.svelte"),
      import("#lib/chat/mention-node"),
      import("#lib/chat/custom-emoji-node"),
    ]);
    return { RichTextEditor, extensions: [MentionNode, CustomEmojiNode.configure({ image: (id) => workspace.customEmojiImage(id, composerOrigin) })] };
  }

  /** Sends a sticker on its own, straight away, answering the reply draft if there is one. */
  async function sendSticker(stickerId: string) {
    if (!enabled || busy || editing) return;
    if (direct) {
      refocus = true;
      await direct.send("", undefined, stickerId);
      return;
    }
    if (!channelId) return;
    const reply = replyTo?.id;
    refocus = true;
    if (await workspace.run("message", "send_message", { channelId, text: "", stickerId, ...(reply ? { replyTo: reply } : {}) }) && reply) {
      oncancelreply?.();
    }
  }

  function insertTimestamp(token: string) {
    const before = editor ? editorCharBefore(editor) : message.slice(0, field?.selectionStart ?? message.length).slice(-1);
    void insertText(paddedTimestamp(token, before));
  }

  /** The draft's HTML, or undefined when it has no formatting; reports an error and returns null when it has too much. */
  function draftHtml(text: string) {
    const markup = rich && text && editor ? formattedHtml(editor) : undefined;
    // Typed `:name:` shortcodes in an unformatted draft become server emojis.
    const typed = rich && text && !markup ? replaceTypedShortcodes(text, customEmojis)?.html : undefined;
    const html = markup ? sanitizeChatHtml(markup) || undefined : typed;
    if ((markup?.length ?? 0) <= maxChatHtmlLength && (html?.length ?? 0) <= maxChatHtmlLength) return html;
    reportDraft($_("chat.composer.tooMuchFormatting"));
    return null;
  }

  async function saveEdit(target: EditDraft, text: string) {
    if (!enabled || busy || draftTooLong || !onsaveedit || (!text && !target.attachment)) return;
    const html = draftHtml(text);
    if (html === null) return;
    if (text === target.text.trim() && (html ?? "") === (target.html ?? "")) { oncanceledit?.(); return; }
    // The editor holds every mention in the edited message, so an empty set clears the old ones.
    const mentions = direct ? undefined : draftMentions() ?? (editor ? { accounts: [], roles: [] } : undefined);
    if (!direct) {
      const limit = workspace.maxWebSocketBytes;
      const request = JSON.stringify({ version: 1, id: Number.MAX_SAFE_INTEGER, type: "message.edit", payload: { messageId: target.id, text, html, mentions } });
      if (limit !== undefined && new TextEncoder().encode(request).byteLength > limit) {
        workspace.actionError = $_("chat.composer.tooLarge");
        return;
      }
    }
    draftError = "";
    if (await onsaveedit(text, html, mentions)) oncanceledit?.();
  }

  /**
   * Sends a recorded voice memo as its own message, answering the reply draft; the typed draft stays. A memo that
   * cannot be sent now joins the draft's files, so Send retries it instead of the recording being lost.
   */
  async function sendVoiceMemo(memo: File) {
    if (!validAttachment(memo)) return;
    if (!(enabled && !editing && attaching && !busy && await deliverVoiceMemo(memo))) keepVoiceMemo(memo);
  }

  async function deliverVoiceMemo(memo: File) {
    if (direct) {
      draftError = "";
      return direct.send("", undefined, undefined, [memo]);
    }
    const snapshot = workspace.view.snapshot;
    if (!snapshot || !channelId) return false;
    const reply = replyTo?.id;
    const origin = workspace.serverOrigin;
    const sent = await workspace.runAction("message", () => uploadAttachments(origin, snapshot.connectionId, channelId, "", [memo], undefined,
      { replyTo: reply }));
    if (sent && reply) oncancelreply?.();
    return sent;
  }

  function keepVoiceMemo(memo: File) {
    const kept = !editing && attaching && files.length < maxAttachmentsPerMessage;
    if (kept) files = [...files, memo];
    reportDraft($_(kept ? "chat.composer.voiceMemoKept" : "chat.composer.voiceMemoNotSent"));
  }

  async function send(event: SubmitEvent) {
    event.preventDefault();
    const text = message.trim();
    if (editing) {
      await saveEdit(editing, text);
      return;
    }
    if (!enabled || busy || draftTooLong || (!text && !files.length)) return;
    const html = draftHtml(text);
    if (html === null) return;
    if (direct) {
      const attachments = files;
      if (attachments.length && !attaching) {
        reportDraft($_("chat.composer.noUpload"));
        return;
      }
      if (!attachments.every(validAttachment)) return;
      draftError = "";
      refocus = true;
      if (await direct.send(text, html, undefined, attachments.length ? attachments : undefined)) {
        editor?.commands.clearContent();
        message = "";
        files = [];
      }
      return;
    }
    const snapshot = workspace.view.snapshot;
    if (!snapshot || !channelId) return;
    const attachments = files;
    if (attachments.length && !attaching) {
      workspace.actionError = $_("chat.composer.noUpload");
      return;
    }
    if (!attachments.every(validAttachment)) return;
    const mentions = draftMentions();
    const reply = replyTo?.id;
    const payload = { channelId, text, html, ...(reply ? { replyTo: reply } : {}), ...(mentions ? { mentions } : {}) };
    const limit = workspace.maxWebSocketBytes;
    if (!attachments.length && limit !== undefined) {
      const request = JSON.stringify({ version: 1, id: Number.MAX_SAFE_INTEGER, type: "message.send", payload });
      if (new TextEncoder().encode(request).byteLength > limit) {
        workspace.actionError = $_("chat.composer.tooLarge");
        return;
      }
    }
    const origin = workspace.serverOrigin;
    refocus = true;
    const sent = attachments.length
      ? await workspace.runAction("message", () => uploadAttachments(origin, snapshot.connectionId, channelId, text, attachments, html,
        { replyTo: reply, mentions }))
      : await workspace.run("message", "send_message", payload);
    if (sent) {
      editor?.commands.clearContent();
      message = "";
      files = [];
      plainMentions = [];
      mention = null;
      if (reply) oncancelreply?.();
    }
  }
</script>

{#snippet actions()}
  {#if attaching && !editing}
    <input type="file" multiple hidden bind:this={fileInput} onchange={(event) => {
      attachFiles(event.currentTarget.files ?? []);
      event.currentTarget.value = "";
    }} />
    <IconButton label={$_("chat.composer.attach")} disabled={!enabled || busy || files.length >= maxAttachmentsPerMessage}
      onclick={() => fileInput?.click()}><Paperclip size={17} /></IconButton>
  {/if}
  <EmojiPicker bind:open={pickerOpen} disabled={!enabled || busy} onpick={(emoji) => void insertEmoji(emoji)}
    {customEmojis} origin={composerOrigin} oncustom={(emoji) => void insertCustomEmoji(emoji)}
    triggerClass={buttonVariants({ variant: "outline", size: "icon", class: "icon-button" })}>
    <Smile size={17} />
  </EmojiPicker>
  {#if !editing && customEmojis.some(({ kind }) => kind === "sticker")}
    <StickerPicker stickers={customEmojis} origin={composerOrigin} disabled={!enabled || busy} onpick={(id) => void sendSticker(id)}
      triggerClass={buttonVariants({ variant: "outline", size: "icon", class: "icon-button" })} />
  {/if}
  <TimestampPicker disabled={!enabled || busy} oninsert={insertTimestamp}
    triggerClass={buttonVariants({ variant: "outline", size: "icon", class: "icon-button" })} />
  {#if attaching && !editing}
    <VoiceMemoButton disabled={!enabled || busy} maxBytes={attachmentLimit} bind:recording={voiceRecording}
      onsend={sendVoiceMemo} onerror={reportDraft} />
  {/if}
  <Tooltip text={sendLabel}>{#snippet child({ props })}
    <Button {...props} type="submit" class="send-button" variant="default" aria-label={sendLabel}
      disabled={!enabled || (!message.trim() && !files.length && !editing?.attachment) || busy || draftTooLong}>
      {#if editing}<Check size={17} />{:else}<Send size={17} />{/if}
    </Button>
  {/snippet}</Tooltip>
{/snippet}

<form bind:this={form} class="composer" class:formatted={rich} class:replying={Boolean(replyTo || editing || voiceRecording)} onsubmit={send} onpastecapture={pasteFiles}>
  {#if voiceRecording}
    <div class="reply-draft voice-recording" role="status" aria-label={$_("chat.composer.voiceMemoRecording")}>
      <span class="recording-dot" aria-hidden="true"></span>
      <span class="reply-draft-label"><span class="reply-draft-heading"><strong>{memoClock(voiceRecording.elapsedMs / 1000)}</strong></span>
        <span class="reply-draft-text">{$_("chat.composer.voiceMemoRelease")}</span></span>
    </div>
  {:else if editing}
    <div class="reply-draft" role="status">
      <Pencil size={14} aria-hidden="true" />
      <span class="reply-draft-label"><span class="reply-draft-heading"><strong>{$_("chat.composer.editing")}</strong></span>
        <span class="reply-draft-text">{$_("chat.composer.editingHint")}</span></span>
      <Tooltip text={$_("chat.composer.cancelEditEsc")}>{#snippet child({ props })}
        <button {...props} type="button" class="reply-draft-cancel" aria-label={$_("chat.composer.cancelEdit")} disabled={busy}
          onclick={() => oncanceledit?.()}><X size={14} aria-hidden="true" /></button>
      {/snippet}</Tooltip>
    </div>
  {:else if replyTo}
    <div class="reply-draft" role="status">
      <CornerUpLeft size={14} aria-hidden="true" />
      <span class="reply-draft-label">
        <span class="reply-draft-heading">{$_("chat.composer.replyingTo")} <strong>{replyTo.name}</strong></span>
        {#if replyTo.text}<span class="reply-draft-text">{replyTo.text}</span>{/if}
      </span>
      <Tooltip text={$_("chat.composer.cancelReplyEsc")}>{#snippet child({ props })}
        <button {...props} type="button" class="reply-draft-cancel" aria-label={$_("chat.composer.cancelReply")} disabled={busy}
          onclick={() => oncancelreply?.()}><X size={14} aria-hidden="true" /></button>
      {/snippet}</Tooltip>
    </div>
  {/if}
  {#if candidates.length}
    <ul class="mention-suggestions" role="listbox" aria-label={$_("chat.composer.mentions")}>
      {#each candidates as candidate, index (candidate.kind + candidate.target)}
        <li role="option" aria-selected={index === selectedCandidate}>
          <button type="button" tabindex="-1" onmousedown={(event) => event.preventDefault()} onclick={() => void pickMention(candidate)}
            onmouseenter={() => { activeCandidate = index; }}>
            {#if candidate.kind === "role"}<Users size={14} aria-hidden="true" />{:else}<AtSign size={14} aria-hidden="true" />{/if}
            <span class="truncate">{candidate.label}</span>
            {#if candidate.kind === "role"}<span class="mention-kind">{$_("channelPermissions.role")}</span>{/if}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
  {#if files.length}
    <DraftAttachments {files} disabled={busy} onremove={(removed) => { files = files.filter((file) => file !== removed); }} />
  {/if}
  {#if rich}
    {#await loadRichEditor() then { RichTextEditor, extensions }}
      <RichTextEditor bind:editor {label} placeholder={() => placeholder} editable={enabled && !busy} {extensions}
        onkeydown={editorKeys} onselection={trackEditorMention} onerror={reportDraft} {actions} onupdate={(draft) => {
          message = editorText(draft);
          draftError = "";
          trackEditorMention(draft);
          draftChanged();
        }} />
    {:catch error}
      <p class="form-error" role="alert">{messageFrom(error)}</p>
    {/await}
    {#if draftError}<p class="draft-limit" role="alert">{draftError}</p>{/if}
    {#if draftTooLong}<p class="draft-limit" role="status">Messages can contain up to {textLimit} characters.</p>{/if}
  {:else}
    <Input aria-label={label} {placeholder} disabled={!enabled || busy} maxlength={maxChatTextLength}
      bind:ref={field} bind:value={message} oninput={() => { trackInputMention(); draftChanged(); }} onclick={trackInputMention}
      onkeyup={(event) => { if (event.key === "ArrowLeft" || event.key === "ArrowRight") trackInputMention(); }}
      onkeydown={(event) => { if (mentionKeys(event)) event.preventDefault(); }} onblur={() => { mention = null; }} />
    <div class="message-actions">{@render actions()}</div>
  {/if}
</form>

<style>
  .composer :global(.composer-custom-emoji img) { display: inline-block; height: 1.375em; width: auto; max-width: 4em; vertical-align: -.3em; object-fit: contain; }
  .composer.formatted { grid-template-columns: minmax(0, 1fr); }
  .message-actions { display: flex; align-items: center; gap: .25rem; margin-inline-start: auto; }
  .draft-limit { color: var(--destructive); font-size: var(--type-caption); }
  .reply-draft { grid-column: 1 / -1; display: flex; align-items: center; gap: 8px; }
  .reply-draft {
    min-width: 0;
    padding: .35rem .35rem .35rem .65rem;
    border: 1px solid var(--border);
    border-inline-start: 3px solid var(--primary);
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--primary) 7%, var(--background));
    color: var(--muted-foreground);
    font-size: var(--type-caption);
  }
  /* In the rich editor the strip sits on top of the editor as one control. */
  .composer.formatted.replying .reply-draft { margin-bottom: -8px; border-bottom: 0; border-radius: 0; }
  .reply-draft :global(svg) { flex: none; }
  .reply-draft > :global(svg) { color: var(--primary); }
  .reply-draft-label { display: flex; flex: 1; align-items: baseline; gap: 8px; min-width: 0; }
  .reply-draft-heading { flex: none; }
  .reply-draft-heading strong { color: var(--foreground); font-weight: 600; }
  .reply-draft-text { min-width: 0; overflow: hidden; color: color-mix(in srgb, var(--foreground) 65%, transparent); text-overflow: ellipsis; white-space: nowrap; }
  .reply-draft-cancel {
    display: inline-grid;
    flex: none;
    place-items: center;
    width: 1.5rem;
    height: 1.5rem;
    border-radius: 999px;
    color: var(--muted-foreground);
  }
  .reply-draft.voice-recording { border-inline-start: 1px solid var(--border); }
  .recording-dot { flex: none; width: 8px; height: 8px; border-radius: 999px; background: var(--destructive); animation: recording-pulse 1s ease-in-out infinite; }
  @keyframes recording-pulse { 50% { opacity: .35; } }
  @media (prefers-reduced-motion: reduce) { .recording-dot { animation: none; } }
  .reply-draft-cancel:not(:disabled):hover { background: var(--control-hover); color: var(--foreground); }
  .reply-draft-cancel:focus-visible { outline: 2px solid var(--ring); outline-offset: 1px; }
  .composer { position: relative; }
  /* The composer is its own surface: a card that sits above the chat log rather than a footer panel. */
  .composer :global(.rich-editor) { background: var(--card); }
  .composer :global([data-slot="input"]) { background: var(--card); }
  /* The card's background defines its edge, so drop the outlined border around it. */
  .composer :global(.rich-editor), .composer :global(.tipex-editor) { border: 0; }
  /* It fills the bottom of the pane edge to edge, so square corners and no divider above the toolbar. */
  .composer :global(.rich-editor), .composer :global([data-slot="input"]) { border-radius: 0; }
  .composer :global(.rich-editor .editor-footer) { border-top: 0; }
  .mention-suggestions {
    position: absolute;
    inset-inline: 0;
    bottom: calc(100% + 4px);
    z-index: 20;
    display: grid;
    max-height: 16rem;
    overflow-y: auto;
    padding: 4px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--popover);
    color: var(--popover-foreground);
    box-shadow: 0 8px 24px rgb(0 0 0 / .18);
  }
  .mention-suggestions button { display: flex; align-items: center; gap: 8px; width: 100%; padding: 6px 8px; border-radius: var(--radius-sm); text-align: start; }
  .mention-suggestions [aria-selected="true"] button { background: var(--control-selected); }
  .mention-kind { margin-inline-start: auto; color: var(--muted-foreground); font-size: var(--type-small); }
</style>
