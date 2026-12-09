<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { _ } from "#lib/i18n";
  import { messageTime } from "#lib/time-format";
  import { CornerUpLeft, Pin, Server, SmilePlus } from "@lucide/svelte";
  import { swipeable, type SwipeEndEventDetail } from "@svelte-put/swipeable";
  import type { Snippet } from "svelte";
  import Avatar from "#lib/components/Avatar.svelte";
  import { getChatDisplay } from "#lib/chat/chat-display";
  import EmojiPicker from "#lib/components/EmojiPicker.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import * as ContextMenu from "#lib/components/ui/context-menu/index.js";
  import MemberMenu from "#lib/components/servers/MemberMenu.svelte";
  import { messageFrom, type Channel, type Member, type MessageReaction, type ReplyPreview } from "#lib/connection/client";
  import { parseCustomReaction } from "#lib/chat/custom-emojis";
  import { speech } from "#lib/speech/speech.svelte";
  import { openMenuOnSelection, selectedTextIn } from "#lib/selection-menu";
  import { getWorkspace } from "#lib/workspace";
  import CustomEmojiImage from "./CustomEmojiImage.svelte";

  type MessageHeader = { senderId: string; createdAt: number; editedAt?: number | null };

  let { message, messageId, highlighted = false, mentioned = false, pinned = false, previous, name, showProfilePicture = true, editing = false,
    replyTo, replyName, onopenreply, reactions = [], onreact, onreply, onedit, ondelete, onpin, onmention, sender, speechText, serverName, children }: {
    message: MessageHeader;
    messageId?: string;
    highlighted?: boolean;
    /** The message mentions the reader or one of their roles. */
    mentioned?: boolean;
    pinned?: boolean;
    replyTo?: ReplyPreview | { id: string; missing: true };
    /** Current display name of the replied-to sender. */
    replyName?: string;
    onopenreply?: () => void;
    reactions?: MessageReaction[];
    /** Adds or removes the reader's reaction. Reactions are read-only without it. */
    onreact?: (emoji: string, reacted: boolean) => void;
    onreply?: () => void;
    previous?: MessageHeader;
    name: string;
    showProfilePicture?: boolean;
    /** The message is loaded into the composer for editing. */
    editing?: boolean;
    /** Opens the message for editing in the composer. */
    onedit?: () => void;
    ondelete?: () => Promise<void>;
    onpin?: () => void;
    /** Inserts a mention of the sender into the composer; the name is plain text without it. */
    onmention?: () => void;
    /**
     * Right-clicking the sender's name opens their member menu when set. `member` and `channel` are their live
     * connection and its channel, when they are connected.
     */
    sender?: { member?: Member; channel?: Channel; disabled?: boolean };
    /** The message's text, offered as "Copy text", and as "Read aloud" while speech is turned on. */
    speechText?: string;
    /** The original server for a message in a cross-server conversation. */
    serverName?: string;
    children: Snippet;
  } = $props();

  let confirmingDelete = $state(false);
  let busy = $state(false);
  let error = $state("");
  let reactionPickerOpen = $state(false);
  let menuTrigger = $state<HTMLElement | null>(null);
  /** Text highlighted in the message when its menu opened. */
  let selectedText = $state("");
  const canCopy = $derived(Boolean(speechText));
  const canReadAloud = $derived(speech.settings.enabled && speechText !== undefined);
  const hasActions = $derived(Boolean(onedit) || Boolean(ondelete) || Boolean(onpin) || Boolean(onreply) || Boolean(onreact) || canCopy || canReadAloud);
  const missingReply = $derived(replyTo !== undefined && "missing" in replyTo);
  const reply = $derived(replyTo && !("missing" in replyTo) ? replyTo : undefined);

  /** Swipe-to-reply is for touch screens; with a mouse, dragging a message selects its text. */
  const touchScreen = typeof matchMedia === "function" && matchMedia("(pointer: coarse)").matches;
  const swipeReply = $derived(touchScreen && Boolean(onreply));
  /** How far left a message must travel to reply; the reply icon is fully revealed at this point. */
  const replySwipeDistance = 56;
  let settling = $state(false);

  function settleSwipe(node: HTMLElement) {
    settling = true;
    node.style.setProperty("--swipe-distance-x", "0px");
    setTimeout(() => { settling = false; }, 180);
  }

  function swipeEnded(event: CustomEvent<SwipeEndEventDetail>) {
    // Without follow-through the library leaves the message where the finger lifted.
    settleSwipe(event.currentTarget as HTMLElement);
    if (!event.detail.passThreshold || !onreply) return;
    navigator.vibrate?.(10);
    onreply();
  }

  function toggleReaction(emoji: string) {
    reactionPickerOpen = false;
    const current = reactions.find((reaction) => reaction.emoji === emoji);
    onreact?.(emoji, !current?.me);
  }

  async function confirmDelete() {
    if (busy || !ondelete) return;
    busy = true;
    error = "";
    try {
      await ondelete();
      confirmingDelete = false;
    } catch (cause) {
      error = messageFrom(cause);
    } finally {
      busy = false;
    }
  }

  const workspace = getWorkspace();
  /** A custom reaction's `:name:`, or `:deleted:` once the emoji is gone; Unicode reactions are their own label. */
  function reactionLabel(emoji: string) {
    const id = parseCustomReaction(emoji);
    if (!id) return emoji;
    const custom = workspace.customEmojis.find((item) => item.id === id && item.kind === "emoji");
    return custom ? `:${custom.name}:` : ":deleted:";
  }
  function replySummary(preview: ReplyPreview) {
    return preview.text || preview.attachmentName || (preview.stickerId ? $_("chat.sticker") : "");
  }

  const display = getChatDisplay();
  const compact = $derived(display.value.density === "compact");
  /** Opens the shared mention card for the sender when their name or picture is hovered. */
  const authorCard = $derived(`account:${message.senderId}`);
  const elapsed = $derived(message.createdAt - (previous?.createdAt ?? message.createdAt));
  const grouped = $derived(display.value.groupMessages && previous?.senderId === message.senderId &&
    elapsed >= 0 && elapsed <= 5 * 60_000 && !replyTo);
</script>

{#snippet article(props: Record<string, unknown> = {})}
  <article {...props} id={messageId && `chat-message-${messageId}`}
    class={["chat-message", { compact, grouped, highlighted, mentioned, editing, settling, "with-avatar": display.value.showAvatars, "swipe-reply": swipeReply }]}
    style:--reply-swipe-distance="{replySwipeDistance}px"
    use:swipeable={{ direction: "left", threshold: `${replySwipeDistance}px`, followThrough: false, disableTouchEvents: false, enabled: swipeReply }}
    onswipeend={swipeEnded} onpointercancel={(event) => { if (swipeReply) settleSwipe(event.currentTarget); }}
    onpointerup={hasActions ? (event) => { (props.onpointerup as ((event: PointerEvent) => void) | undefined)?.(event); openMenuOnSelection(event); } : undefined}>
    {#if swipeReply}
      <span class="chat-swipe-reply" aria-hidden="true"><CornerUpLeft size={18} /></span>
    {/if}
    {#if replyTo}
      <div class="chat-reply">
        {#if display.value.showAvatars}
          <span class="chat-reply-spine" aria-hidden="true"></span>
        {:else}
          <CornerUpLeft size={13} aria-hidden="true" />
        {/if}
        {#if reply}
          <button type="button" class="chat-reply-target" disabled={!onopenreply} onclick={onopenreply}
            aria-label={$_("chat.message.replyLabel", { name: replyName ?? reply.senderName, text: replySummary(reply) || $_("chat.message.attachmentLower") })}>
            {#if display.value.showAvatars}
              <span class="chat-reply-avatar"><Avatar name={replyName ?? reply.senderName} accountId={reply.senderId} small /></span>
            {/if}
            <strong>{replyName ?? reply.senderName}</strong>
            <span class="chat-reply-text truncate">{replySummary(reply) || $_("chat.message.attachment")}</span>
          </button>
        {:else if missingReply}
          <span class="chat-reply-missing">{$_("chat.message.replyMissing")}</span>
        {/if}
      </div>
    {/if}
    {#if display.value.showAvatars && !grouped}
      {#snippet avatar()}<Avatar {name} accountId={showProfilePicture ? message.senderId : undefined} small={compact} />{/snippet}
      {#if sender}
        <!-- Same as the sender's name: click mentions, right-click opens their member menu. -->
        <div class="chat-author-menu" role="presentation" onpointerdown={(event) => event.stopPropagation()}>
          <MemberMenu accountId={message.senderId} displayName={name} member={sender.member} channel={sender.channel} disabled={sender.disabled}>
            {#snippet trigger(props)}
              <!-- The name button is the keyboard and screen reader path; this is its pointer twin. -->
              <button {...props} type="button" class="chat-avatar-button" data-mention-card={authorCard} tabindex={-1} aria-hidden="true"
                onclick={onmention}>{@render avatar()}</button>
            {/snippet}
          </MemberMenu>
        </div>
      {:else if onmention}
        <button type="button" class="chat-avatar-button" data-mention-card={authorCard} tabindex={-1} aria-hidden="true" onclick={onmention}>{@render avatar()}</button>
      {:else}
        {@render avatar()}
      {/if}
    {/if}
    <div class="chat-content">
      <div class={["chat-meta", { "sr-only": grouped && !display.value.showTimestamps && !pinned }]}>
        {#if sender && !grouped}
          <!-- Keeps a touch long-press on the name from also opening the message menu. -->
          <div class="chat-author-menu" role="presentation" onpointerdown={(event) => event.stopPropagation()}>
            <MemberMenu accountId={message.senderId} displayName={name} member={sender.member} channel={sender.channel} disabled={sender.disabled}>
              {#snippet trigger(props)}
                <button {...props} type="button" class="chat-author" data-mention-card={authorCard} aria-haspopup="menu"
                  aria-label={onmention ? $_("chat.message.mention", { name }) : undefined}
                  onclick={onmention}><strong>{name}</strong></button>
              {/snippet}
            </MemberMenu>
          </div>
        {:else if onmention && !grouped}
          <button type="button" class="chat-author" data-mention-card={authorCard} aria-label={$_("chat.message.mention", { name })} onclick={onmention}><strong>{name}</strong></button>
        {:else}
          <strong class={grouped ? "sr-only" : undefined} data-mention-card={grouped ? undefined : authorCard}>{name}</strong>
        {/if}
        {#if pinned}
          <span class="chat-pin-tag"><Pin size={11} strokeWidth={2.5} aria-hidden="true" />{$_("chat.message.pinned")}</span>
        {/if}
        {#if display.value.showTimestamps}
          <time datetime={new Date(message.createdAt).toISOString()}>{$messageTime.format(message.createdAt)}</time>
        {/if}
        {#if serverName && !grouped}
          <span class="chat-server" title={$_("dm.contacts.messageRoute", { server: serverName })}>
            <Server size={11} aria-hidden="true" /> <span class="truncate">{$_("dm.contacts.messageRoute", { server: serverName })}</span>
          </span>
        {/if}
      </div>
      <div class="chat-body">
        {@render children()}
      </div>
      {#if reactions.length || reactionPickerOpen}
        <div class="chat-reactions" role="group" aria-label={$_("chat.message.reactions")}>
          {#each reactions as reaction (reaction.emoji)}
            {@const customId = parseCustomReaction(reaction.emoji)}
            {@const label = reactionLabel(reaction.emoji)}
            <Tooltip text={label}>{#snippet child({ props })}
            <button {...props} type="button" class="chat-reaction" aria-pressed={reaction.me} disabled={!onreact}
              aria-label={$_(reaction.me ? "chat.message.reactionMine" : "chat.message.reaction", { emoji: label, count: reaction.count })}
              onclick={() => toggleReaction(reaction.emoji)}>
              {#if customId}
                <span aria-hidden="true" class="custom-reaction">
                  <CustomEmojiImage id={customId} alt={label}>
                    {#snippet fallback()}<span class="custom-reaction-missing">{label}</span>{/snippet}
                  </CustomEmojiImage>
                </span>
              {:else}
                <span aria-hidden="true">{reaction.emoji}</span>
              {/if}
              <span aria-hidden="true">{reaction.count}</span>
            </button>
            {/snippet}</Tooltip>
          {/each}
          {#if onreact}
            <EmojiPicker bind:open={reactionPickerOpen} label={$_("chat.message.addReaction")} side="top" align="start" triggerClass="chat-reaction add-reaction"
              onpick={(emoji) => toggleReaction(emoji)}
              customEmojis={workspace.customEmojis} oncustom={({ id }) => toggleReaction(`custom:${id}`)}>
              <SmilePlus size={14} aria-hidden="true" />
            </EmojiPicker>
          {/if}
        </div>
      {/if}
    </div>
  </article>
{/snippet}

{#if hasActions}
  <ContextMenu.Root onOpenChange={(open) => { selectedText = open && menuTrigger ? selectedTextIn(menuTrigger) : ""; }}>
    <ContextMenu.Trigger bind:ref={menuTrigger} class="select-text">
      {#snippet child({ props })}{@render article(props)}{/snippet}
    </ContextMenu.Trigger>
    <ContextMenu.Content class="max-w-[calc(100vw-1rem)]">
      {#if selectedText}
        <ContextMenu.Item onSelect={() => void navigator.clipboard.writeText(selectedText).catch(() => {})}>{$_("chat.message.copySelection")}</ContextMenu.Item>
      {/if}
      {#if canCopy}<ContextMenu.Item onSelect={() => void navigator.clipboard.writeText(speechText ?? "").catch(() => {})}>{$_("chat.message.copyText")}</ContextMenu.Item>{/if}
      {#if onreply}<ContextMenu.Item onSelect={onreply}>{$_("chat.message.reply")}</ContextMenu.Item>{/if}
      {#if onreact}<ContextMenu.Item onSelect={() => { reactionPickerOpen = true; }}>{$_("chat.message.addReaction")}</ContextMenu.Item>{/if}
      {#if canReadAloud}
        <ContextMenu.Item onSelect={() => void speech.readMessage(name, speechText ?? "")}>{$_("chat.message.readAloud")}</ContextMenu.Item>
        {#if speech.speaking}
          <ContextMenu.Item onSelect={() => speech.stop()}>{$_("chat.message.stopReading")}</ContextMenu.Item>
        {/if}
      {/if}
      {#if onedit}<ContextMenu.Item onSelect={onedit}>{$_("chat.message.edit")}</ContextMenu.Item>{/if}
      {#if onpin}
        <ContextMenu.Item disabled={busy} onSelect={onpin}>{pinned ? $_("chat.message.unpin") : $_("chat.message.pin")}</ContextMenu.Item>
      {/if}
      {#if ondelete}
        <ContextMenu.Item variant="destructive" onSelect={() => { error = ""; confirmingDelete = true; }}>{$_("chat.message.delete")}</ContextMenu.Item>
      {/if}
    </ContextMenu.Content>
  </ContextMenu.Root>
{:else}
  {@render article()}
{/if}
{#if ondelete}
  <Modal bind:open={confirmingDelete} title={$_("chat.message.deleteTitle")} description={$_("chat.message.deleteDescription")} dismissible={!busy}>
    {#if error}<p class="form-error" role="alert">{error}</p>{/if}
    <div class="dialog-actions">
      <Button variant="outline" disabled={busy} onclick={() => { confirmingDelete = false; }}>{$_("common.cancel")}</Button>
      <Button variant="destructive" disabled={busy} onclick={confirmDelete}>{busy ? $_("chat.message.deleting") : $_("common.delete")}</Button>
    </div>
  </Modal>
{/if}

<style>
  .chat-message {
    --chat-avatar-size: 2rem;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-items: start;
    gap: 10px;
    padding: calc(var(--ui-gap) * .55) var(--ui-gap);
  }
  .chat-message:hover { background: var(--control-hover); }
  .chat-message.editing { background: color-mix(in srgb, var(--primary) 8%, transparent); box-shadow: inset 3px 0 var(--primary); }
  .chat-message.highlighted { background: var(--control-hover); box-shadow: inset 3px 0 var(--primary); }
  .chat-message.mentioned { background: color-mix(in srgb, var(--primary) 9%, transparent); box-shadow: inset 3px 0 color-mix(in srgb, var(--primary) 70%, transparent); }
  .chat-message.mentioned:hover { background: color-mix(in srgb, var(--primary) 14%, transparent); }
  .chat-reply {
    grid-column: 1 / -1;
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    margin-bottom: -2px;
    color: var(--muted-foreground);
    font-size: var(--type-small);
  }
  .chat-message.with-avatar .chat-reply { padding-inline-start: calc(var(--chat-avatar-size) + 10px); }
  .chat-message.compact.with-avatar .chat-reply { padding-inline-start: calc(var(--chat-avatar-size) + 6px); }
  /* An elbow from above the sender's avatar to the quoted message. */
  .chat-reply-spine {
    position: absolute;
    top: 50%;
    left: calc(var(--chat-avatar-size) / 2);
    width: calc(var(--chat-avatar-size) / 2 + 4px);
    height: calc(50% + 6px);
    border-top: 2px solid color-mix(in srgb, var(--muted-foreground) 45%, transparent);
    border-left: 2px solid color-mix(in srgb, var(--muted-foreground) 45%, transparent);
    border-top-left-radius: 6px;
  }
  .chat-reply :global(svg) { flex: none; }
  .chat-reply-target {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    color: inherit;
    text-align: start;
  }
  .chat-reply-target:not(:disabled) { cursor: pointer; }
  .chat-reply-target:not(:disabled):hover .chat-reply-text { color: var(--foreground); }
  .chat-reply-avatar { flex: none; display: inline-flex; }
  .chat-reply-avatar :global(.member-avatar), .chat-reply-avatar :global([data-slot="avatar"]) { width: 1rem; height: 1rem; font-size: .5rem; }
  .chat-reply-target strong { flex: none; color: var(--foreground); font-weight: 600; opacity: .85; }
  .chat-reply-text { color: color-mix(in srgb, var(--foreground) 70%, transparent); }
  .chat-reply-missing { font-style: italic; }
  .chat-reactions { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 4px; }
  .chat-reactions :global(.chat-reaction) {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-height: 1.6rem;
    padding: 0 7px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--card);
    font-size: var(--type-small);
    font-variant-numeric: tabular-nums;
  }
  .chat-reactions :global(.chat-reaction:not(:disabled):hover) { background: var(--control-hover); }
  .chat-reactions :global(.chat-reaction[aria-pressed="true"]) {
    border-color: color-mix(in srgb, var(--primary) 60%, transparent);
    background: color-mix(in srgb, var(--primary) 16%, transparent);
    color: var(--primary);
  }
  .chat-reactions :global(.add-reaction) { color: var(--muted-foreground); }
  .custom-reaction { display: inline-flex; align-items: center; }
  .custom-reaction :global(img) { width: auto; height: 1.15rem; max-width: 2.5rem; object-fit: contain; }
  .custom-reaction-missing { color: var(--muted-foreground); opacity: .7; }
  /* Swipe left to reply: the message slides with the finger and reveals a reply icon at the right edge. */
  .chat-message.swipe-reply {
    --reply-swipe-offset: clamp(calc(-1 * var(--reply-swipe-distance)), var(--swipe-distance-x, 0px), 0px);
    position: relative;
    overflow-x: clip;
    touch-action: pan-y;
  }
  .chat-message.swipe-reply > :not(.chat-swipe-reply) { transform: translateX(var(--reply-swipe-offset)); }
  .chat-swipe-reply {
    position: absolute;
    top: 50%;
    right: 12px;
    display: grid;
    place-items: center;
    width: 2rem;
    height: 2rem;
    border-radius: 999px;
    background: color-mix(in srgb, var(--primary) 20%, transparent);
    color: var(--primary);
    transform: translate(calc(var(--reply-swipe-distance) + 12px + var(--reply-swipe-offset)), -50%);
    pointer-events: none;
  }
  .chat-message.settling > *, .chat-message.settling .chat-swipe-reply { transition: transform 180ms ease-out; }
  @media (prefers-reduced-motion: reduce) {
    .chat-message.settling > *, .chat-message.settling .chat-swipe-reply { transition: none; }
  }
  .chat-message.compact {
    --chat-avatar-size: 1.5rem;
    gap: 6px;
    padding-block: calc(var(--ui-gap) * .2);
    line-height: 1.35;
  }
  .chat-message.with-avatar { grid-template-columns: var(--chat-avatar-size) minmax(0, 1fr); }
  .chat-content { grid-column: -2; min-width: 0; }
  .chat-pin-tag {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    align-self: center;
    padding: 0 6px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--primary) 20%, transparent);
    color: var(--primary);
    font-size: var(--type-small);
    font-weight: 600;
    line-height: 1.5;
  }
  .chat-meta { display: flex; flex-wrap: wrap; align-items: baseline; gap: 0 8px; }
  .chat-meta strong, .chat-body :global(p) { overflow-wrap: anywhere; }
  .chat-author { padding: 0; border: 0; background: none; color: inherit; font: inherit; text-align: start; cursor: pointer; overflow-wrap: anywhere; }
  .chat-author:hover strong { text-decoration: underline; }
  .chat-author-menu { display: contents; }
  .chat-avatar-button { display: inline-flex; padding: 0; border: 0; border-radius: 999px; background: none; cursor: pointer; }
  .chat-meta time { color: var(--muted-foreground); font-size: var(--type-small); }
  .chat-server { display: inline-flex; align-items: center; gap: .25rem; align-self: center; max-width: min(100%, 14rem); padding: 0 .375rem; border: 1px solid var(--border); border-radius: var(--radius-sm); color: var(--muted-foreground); font-size: var(--type-small); }
  .chat-server :global(svg) { flex: none; }
  .chat-body { min-width: 0; }
  .chat-body :global(p) { white-space: pre-wrap; }
  .chat-message.grouped { padding-block-start: 0; }
  .grouped .chat-content:has(time) {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: baseline;
    column-gap: 8px;
  }
  .grouped .chat-meta { grid-column: 2; grid-row: 1; white-space: nowrap; }
  .grouped .chat-body { grid-column: 1; grid-row: 1; }
</style>
