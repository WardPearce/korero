<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { ArrowLeft, BellRing, ExternalLink, LockKeyhole } from "@lucide/svelte";
  import { onMount, tick, untrack } from "svelte";
  import ChatMessage from "./ChatMessage.svelte";
  import ChatComposer from "./ChatComposer.svelte";
  import MessageEmbeds from "./embeds/MessageEmbeds.svelte";
  import { followEmbeds } from "#lib/chat/follow-embeds";
  import StickerMessage from "./StickerMessage.svelte";
  import RichMessage from "./RichMessage.svelte";
  import OlderMessages from "./OlderMessages.svelte";
  import IconButton from "#lib/components/IconButton.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import { directRequest, isSameDirectMessage, messageFrom, type DirectMessage, type DirectMessageChange,
    type DirectMessageReference } from "#lib/connection/client";
  import { archiveMessages, countSince, openConversation, watchConversation, withoutDeleted,
    type ArchivedDirectMessage, type OpenedConversation } from "#lib/chat/direct-archive";
  import { encodeDirectContent, type DirectCursor, type DirectPacket, type DirectPage, type DirectPeer } from "#lib/chat/direct-crypto";
  import { preferences } from "#lib/preferences";
  import { getWorkspace } from "#lib/workspace";
  import { watchPokes, type LoggedPoke } from "#lib/pokes/poke-log";
  import { getPokes, pokeAvailability } from "#lib/pokes/pokes.svelte";
  import { _, t } from "#lib/i18n";
  import { messageTime } from "#lib/time-format";

  const pageSize = 50;
  let { accountId, focus, onback }: {
    accountId: string;
    /** A message to scroll to and highlight once the conversation opens. */
    focus?: { id: string; createdAt: number };
    onback: () => void;
  } = $props();
  const workspace = getWorkspace();
  const snapshot = $derived(workspace.view.snapshot!);
  const policy = $derived(snapshot.directMessages!);
  const online = $derived(snapshot.presence.some((peer) => peer.accountId === accountId));
  const canSendDirectMessages = $derived(policy.canSend ?? snapshot.serverPermissions.includes("text"));
  const canSend = $derived(canSendDirectMessages && (online || policy.persistent || policy.offlineDelivery === true));
  let peer = $state.raw<DirectPeer>();
  let conversation = $state.raw<OpenedConversation["conversation"]>();
  let mode = $state<"loading" | "unverified" | "verified" | "error">("loading");
  let pinKey = "";
  let verificationOpen = $state(false);
  let confirmation = $state("");
  let verificationError = $state("");
  let verificationPending = $state(false);
  let retry: { content: string; packet: DirectPacket } | undefined;
  let externalUrl = $state("");
  let pending = $state(false);
  let error = $state("");
  /** The sent message loaded into the composer for editing. */
  let editing = $state.raw<{ message: DirectMessageReference; text: string; html?: string } | null>(null);
  let historyLoaded = $state(false);
  let historyReady = $state(false);
  let changesDuringHistory: DirectMessageChange[] | undefined;
  let next = $state.raw<DirectCursor | null>(null);
  let list: HTMLDivElement | undefined;
  let lastMessageId: string | undefined;
  let limit = pageSize;
  let stopArchive: (() => void) | undefined;
  let active = true;
  let archived = $state.raw<{ messages: ArchivedDirectMessage[]; total: number }>({ messages: [], total: 0 });
  let archiveReady = $state(false);
  /** Packets that failed verification or decryption. They are shown but never archived. */
  let failed = $state.raw<DirectMessage[]>([]);
  let highlighted = $state<string | null>(null);
  const ownId = $derived(snapshot.account.id);
  // The conversation belongs to the session it opened in. A reconnect remounts it.
  const scope = untrack(() => ({ serverId: workspace.serverId, ownerId: snapshot.account.id, connectionId: snapshot.connectionId }));
  const safetyCode = $derived(conversation?.safetyCode.match(/.{4}/g)?.join(" ") ?? "");
  type Entry = { message: DirectMessageReference & { createdAt: number; editedAt?: number | null }; content?: ArchivedDirectMessage };
  const messages = $derived.by(() => {
    const entries = new Map<string, Entry>();
    for (const message of failed) entries.set(messageKey(message), { message });
    for (const content of archived.messages) entries.set(messageKey(content), { message: content, content });
    return [...entries.values()].sort((a, b) => a.message.createdAt - b.message.createdAt || a.message.id.localeCompare(b.message.id));
  });
  const hasOlder = $derived(Boolean(next) || archived.total > archived.messages.length);
  const pokes = getPokes();
  let loggedPokes = $state.raw<LoggedPoke[]>([]);
  const peerName = $derived(peer?.displayName ?? $_("dm.conversation.contact"));
  const pokeState = $derived(pokeAvailability(snapshot, accountId));
  const pokeWait = $derived(pokes.cooldown(workspace.serverOrigin));
  const pokeLabel = $derived(pokeState === "offline" ? $_("dm.conversation.pokeOffline", { name: peerName })
    : pokeWait ? $_("dm.conversation.pokeWait", { seconds: pokeWait }) : $_("dm.conversation.poke", { name: peerName }));
  type TimelineItem = { kind: "message"; key: string; entry: Entry; previous?: Entry["message"] } | { kind: "poke"; key: string; poke: LoggedPoke };
  /** Messages with this device's logged pokes between them, oldest first. */
  const timeline = $derived.by(() => {
    // While older messages are unloaded, older pokes would appear out of place above the first message.
    const since = hasOlder ? messages[0]?.message.createdAt ?? Infinity : -Infinity;
    const shown = loggedPokes.filter(({ createdAt }) => createdAt >= since);
    const items: TimelineItem[] = [];
    let pokeIndex = 0;
    let previous: Entry["message"] | undefined;
    for (const entry of messages) {
      while (pokeIndex < shown.length && shown[pokeIndex]!.createdAt <= entry.message.createdAt) {
        const poke = shown[pokeIndex++]!;
        items.push({ kind: "poke", key: `poke:${poke.key}`, poke });
        previous = undefined;
      }
      items.push({ kind: "message", key: messageKey(entry.message), entry, previous });
      previous = entry.message;
    }
    for (const poke of shown.slice(pokeIndex)) items.push({ kind: "poke", key: `poke:${poke.key}`, poke });
    return items;
  });

  $effect(() => {
    const subscription = watchPokes(scope.serverId, scope.ownerId, accountId).subscribe({
      next: (value) => { loggedPokes = value; },
      error: () => { loggedPokes = []; },
    });
    return () => subscription.unsubscribe();
  });

  onMount(() => {
    const unwatch = workspace.watchDirectChanges(scope.connectionId, (change) => {
      if (!isInConversation(change.message, scope.ownerId)) return;
      changesDuringHistory?.push(change);
      if (change.type === "delete") failed = failed.filter((message) => !isSameDirectMessage(message, change.message));
    });
    void open();
    return () => {
      active = false;
      stopArchive?.();
      unwatch();
    };
  });

  function readArchive() {
    stopArchive?.();
    if (!active) return Promise.resolve();
    return new Promise<void>((resolve, reject) => {
      const subscription = watchConversation(scope.serverId, scope.ownerId, accountId, limit).subscribe({
        next: (value) => { archived = value; archiveReady = true; resolve(); },
        error: (cause) => { archiveReady = false; reject(cause); },
      });
      stopArchive = () => { subscription.unsubscribe(); resolve(); };
    });
  }

  $effect(() => {
    // The workspace archives live packets too. This pass only finds the ones that fail to verify.
    const live = (workspace.view.directMessages ?? []).filter((message) => isInConversation(message, ownId));
    if (!conversation || !live.length) return;
    void archiveMessages(scope, live).then(addFailed);
  });

  function addFailed(messages: DirectMessage[]) {
    const fresh = messages.filter((message) => !failed.some((known) => isSameDirectMessage(known, message)));
    if (fresh.length) failed = [...failed, ...fresh];
  }

  function isInConversation({ senderId, recipientId }: DirectMessageReference, ownId: string) {
    return (senderId === ownId && recipientId === accountId) || (senderId === accountId && recipientId === ownId);
  }

  function messageKey({ id, senderId, recipientId }: DirectMessageReference) {
    return `${senderId}/${recipientId}/${id}`;
  }

  $effect.pre(() => {
    const latest = timeline.at(-1)?.key;
    if (latest && latest !== lastMessageId && !highlighted && list && list.scrollHeight - list.scrollTop - list.clientHeight < 90) {
      void scrollToBottom();
    }
    lastMessageId = latest;
  });

  function attachLog(element: HTMLDivElement) {
    list = element;
    let atLatest = true;
    const record = () => { atLatest = element.scrollHeight - element.scrollTop - element.clientHeight < 2; };
    element.addEventListener("scroll", record);
    const stopFollowing = followEmbeds(element, () => atLatest);
    void scrollToBottom();
    return () => {
      element.removeEventListener("scroll", record);
      stopFollowing();
      if (list === element) list = undefined;
    };
  }

  async function scrollToBottom() {
    await tick();
    if (list) list.scrollTop = list.scrollHeight;
  }

  async function open() {
    mode = "loading";
    error = "";
    try {
      const opened = await openConversation(scope, accountId);
      peer = opened.peer;
      pinKey = opened.pinKey;
      conversation = opened.conversation;
      const pinned = await preferences.local.get(pinKey);
      mode = pinned ? "verified" : "unverified";
    } catch (cause) {
      error = messageFrom(cause);
      mode = "error";
      return;
    }
    try {
      if (focus) await showFocus(focus);
      else await readArchive();
      if (active && policy.persistent) {
        await loadHistory();
        await readArchive();
      }
      if (!highlighted) await scrollToBottom();
    } catch {
      // The history loader can retry when the reader reaches the top.
    } finally {
      historyReady = true;
    }
  }

  async function showFocus(target: { id: string; createdAt: number }) {
    limit = Math.max(limit, await countSince(scope.serverId, scope.ownerId, accountId, target.createdAt) + 10);
    highlighted = target.id;
    await readArchive();
    await tick();
    const element = document.getElementById(`chat-message-${target.id}`);
    if (element && list?.contains(element)) {
      element.tabIndex = -1;
      element.scrollIntoView({ block: "center" });
      element.focus({ preventScroll: true });
    }
  }

  function showVerification() {
    confirmation = "";
    verificationError = "";
    verificationOpen = true;
  }

  async function verifyContact(event: SubmitEvent) {
    event.preventDefault();
    if (mode !== "unverified" || !conversation || verificationPending) return;
    const code = conversation.safetyCode;
    if (confirmation.replace(/[\s-]/g, "").toLowerCase() !== code) {
      verificationError = t("dm.conversation.codesDiffer");
      return;
    }
    verificationPending = true;
    verificationError = "";
    try {
      await preferences.transaction("rw", preferences.local, async () => {
        const pinned = await preferences.local.get(pinKey);
        if (pinned && pinned.value !== code) throw new Error(t("dm.conversation.identityChanged"));
        if (!pinned) await preferences.local.add({ key: pinKey, value: code });
      });
      confirmation = "";
      mode = "verified";
      verificationOpen = false;
    } catch (cause) {
      verificationError = messageFrom(cause);
    } finally {
      verificationPending = false;
    }
  }

  /** Fetches a server history page into the archive. Without `before` it fetches the newest page. */
  async function loadHistory(before?: DirectCursor) {
    changesDuringHistory = [];
    try {
      const page = await directRequest<DirectPage>(scope.connectionId, "direct.history", { accountId, before });
      // A delete can arrive while the server's history response is in flight.
      addFailed(await archiveMessages(scope, withoutDeleted(page.messages, changesDuringHistory)));
      next = page.next;
      historyLoaded = true;
    } finally {
      changesDuringHistory = undefined;
    }
  }

  async function loadOlder() {
    if (!archiveReady) await readArchive();
    if (policy.persistent && !historyLoaded) {
      await loadHistory();
      await readArchive();
      return true;
    }
    if (!hasOlder) return false;
    const shown = archived.messages.length;
    // Fetch from the server only once the archive has nothing older to show.
    if (next && archived.total <= shown) await loadHistory(next);
    limit = Math.max(limit, shown + pageSize);
    await readArchive();
    return true;
  }

  function confirmLink(url: string) {
    externalUrl = url;
  }

  function openLink() {
    window.open(externalUrl, "_blank", "noopener,noreferrer");
    externalUrl = "";
  }

  function fits(content: string) {
    return new TextEncoder().encode(content).length <= policy.maxBytes;
  }

  async function edit(message: DirectMessageReference, text: string, html?: string) {
    if (!conversation || !canSend || pending) return false;
    const content = encodeDirectContent(text, html);
    if (!fits(content)) {
      error = t("dm.conversation.tooLong", { bytes: policy.maxBytes });
      return false;
    }
    pending = true;
    error = "";
    try {
      await directRequest(scope.connectionId, "direct.edit", await conversation.encrypt(content, message.id));
      return true;
    } catch (cause) {
      error = messageFrom(cause);
      return false;
    } finally {
      pending = false;
    }
  }

  async function remove(message: DirectMessageReference) {
    await directRequest(scope.connectionId, "direct.delete", { accountId, id: message.id });
  }

  async function send(text: string, html?: string, stickerId?: string) {
    if ((mode !== "verified" && mode !== "unverified") || !conversation || !canSend || pending || (!text && !stickerId)) return false;
    const content = encodeDirectContent(text, html, stickerId);
    if (!fits(content)) {
      error = t("dm.conversation.tooLong", { bytes: policy.maxBytes });
      return false;
    }
    pending = true;
    error = "";
    try {
      const packet = retry?.content === content ? retry.packet : await conversation.encrypt(content);
      retry = { content, packet };
      await directRequest(scope.connectionId, "direct.send", packet);
      retry = undefined;
      highlighted = null;
      await scrollToBottom();
      return true;
    } catch (cause) {
      error = messageFrom(cause);
      return false;
    } finally {
      pending = false;
    }
  }
</script>

<header class="workspace-header">
  <IconButton label={$_("dm.conversation.back")} onclick={onback}><ArrowLeft size={18} /></IconButton>
  <div class="flex-content">
    <div class="breadcrumb truncate">{$_("dm.conversation.breadcrumb", { server: workspace.serverTitle })}</div>
    <h2 class="truncate">{peer?.displayName ?? $_("dm.conversation.conversation")}</h2>
  </div>
  {#if pokeState !== "unavailable"}
    <!-- The wrapper keeps the explanation visible on hover while the button is disabled. -->
    <Tooltip text={pokeLabel}>{#snippet child({ props })}
    <span {...props}>
      <IconButton label={pokeLabel} tooltip={false} disabled={pokeState !== "available" || pokeWait > 0}
        onclick={() => workspace.showPoke({ accountId, displayName: peerName })}>
        <BellRing size={18} aria-hidden="true" />
      </IconButton>
    </span>
    {/snippet}</Tooltip>
  {/if}
  {#if mode === "unverified" || mode === "verified"}
    <Button variant="outline" aria-haspopup="dialog" onclick={showVerification}>
      <LockKeyhole size={16} aria-hidden="true" />
      {mode === "verified" ? $_("dm.conversation.safetyCode") : $_("dm.conversation.verifySafetyCode")}
    </Button>
  {:else}
    <LockKeyhole size={18} aria-label={$_("dm.conversation.encryption")} />
  {/if}
</header>

{#if (mode === "verified" || mode === "unverified") && conversation}
  <section class="workspace chat-workspace" aria-label={$_("dm.conversation.label")}>
    <div class="chat-log" data-infinite-wrapper {@attach attachLog} role="log" aria-label={$_("dm.conversation.log")}>
      {#if historyReady}
        <OlderMessages available={hasOlder || !archiveReady || (policy.persistent && !historyLoaded)} load={loadOlder} />
      {/if}
      {#each timeline as item (item.key)}
        {#if item.kind === "poke"}
          {@const poke = item.poke}
          {@const pokeText = $_(poke.direction === "sent" ? "dm.conversation.youPoked" : "dm.conversation.pokedYou", { name: peerName })}
          <p class="poke-line">
            <BellRing size={14} aria-hidden="true" />
            <span class="min-w-0 wrap-anywhere">
              {poke.message ? $_("dm.conversation.pokeMessage", { text: pokeText, message: poke.message }) : pokeText}
            </span>
            <time datetime={new Date(poke.createdAt).toISOString()}>{$messageTime.format(poke.createdAt)}</time>
          </p>
        {:else}
        {@const { message, content } = item.entry}
        {@const name = message.senderId === snapshot.account.id ? snapshot.account.displayName : peer?.displayName ?? content?.peerName ?? $_("dm.conversation.contact")}
        {@const own = message.senderId === snapshot.account.id}
        {@const previous = item.previous}
        {#if content}
          <ChatMessage {message} {previous} {name} messageId={message.id} highlighted={highlighted === message.id}
            editing={editing?.message.id === message.id}
            onedit={own && canSendDirectMessages && !content.stickerId ? () => { editing = { message, text: content.text, html: content.html }; } : undefined}
            ondelete={own ? () => remove(message) : undefined}>
            {#if content.stickerId}
              <StickerMessage stickerId={content.stickerId} />
            {:else}
              <RichMessage text={content.text} html={content.html} edited={message.editedAt} onlink={confirmLink} />
            {/if}
            <MessageEmbeds text={content.text} html={content.html} origin={workspace.serverOrigin} onlink={confirmLink} />
          </ChatMessage>
        {:else}
          <ChatMessage {message} {previous} {name} messageId={message.id} ondelete={own ? () => remove(message) : undefined}>
            <p class="form-error">{$_("dm.conversation.undecryptable")}</p>
          </ChatMessage>
        {/if}
        {/if}
      {:else}
        <div class="chat-empty">
          <LockKeyhole size={23} />
          <p>{!historyReady ? $_("dm.conversation.loadingMessages") : $_("dm.conversation.empty")}</p>
        </div>
      {/each}
    </div>
    {#if error}<p class="form-error px-3" role="alert">{error}</p>{/if}
    {#if !canSendDirectMessages}
      <p class="px-3 text-sm text-muted-foreground">{$_("dm.conversation.roleCannotSend")}</p>
    {:else if !online && !policy.persistent && !policy.offlineDelivery}
      <p class="px-3 text-sm text-muted-foreground">{$_("dm.conversation.offlineNotRetained")}</p>
    {:else if !online}
      <p class="px-3 text-sm text-muted-foreground">{$_("dm.conversation.offlineQueued")}</p>
    {/if}
    <ChatComposer enabled={canSend} direct={{ busy: pending, maxBytes: policy.maxBytes, send }} autofocus={!focus}
      editing={editing ? { id: editing.message.id, text: editing.text, html: editing.html } : undefined}
      oncanceledit={() => { editing = null; }}
      onsaveedit={(text, html) => editing ? edit(editing.message, text, html) : Promise.resolve(false)} />
  </section>
  <Modal bind:open={() => Boolean(externalUrl), (open) => { if (!open) externalUrl = ""; }} title={$_("dm.conversation.externalTitle")}
    description={$_("dm.conversation.externalDescription")}>
    {#snippet icon()}<ExternalLink size={20} aria-hidden="true" />{/snippet}
    <div class="key-display mb-3"><code dir="ltr">{externalUrl}</code></div>
    <div class="dialog-actions">
      <Button variant="outline" onclick={() => { externalUrl = ""; }}>{$_("common.cancel")}</Button>
      <Button onclick={openLink}>{$_("dm.conversation.openInBrowser")}</Button>
    </div>
  </Modal>
  <Modal bind:open={verificationOpen} title={$_("dm.conversation.compareTitle")} dismissible={!verificationPending}
    description={mode === "verified"
      ? $_("dm.conversation.verifiedDescription")
      : $_("dm.conversation.compareDescription", { name: peerName })}>
    {#snippet icon()}<LockKeyhole size={20} aria-hidden="true" />{/snippet}
    {#if verificationError}<p class="form-error" role="alert">{verificationError}</p>{/if}
    <form class="dialog-form" onsubmit={verifyContact}>
      <p class="key-display font-mono select-all">{safetyCode}</p>
      {#if mode === "unverified"}
        <label>{$_("dm.conversation.codeFromContact")}
          <Input required bind:value={confirmation} spellcheck={false} autocomplete="off" disabled={verificationPending} />
        </label>
      {/if}
      <div class="dialog-actions">
        <Button variant="outline" onclick={() => { verificationOpen = false; }} disabled={verificationPending}>{$_("common.back")}</Button>
        {#if mode === "unverified"}
          <Button type="submit" disabled={verificationPending}>{verificationPending ? $_("dm.conversation.verifying") : $_("dm.conversation.verifySafetyCode")}</Button>
        {/if}
      </div>
    </form>
  </Modal>
{:else}
  <div class="workspace">
    {#if error}<p class="form-error" role="alert">{error}</p>{/if}
    {#if mode === "loading"}
      <p role="status">{$_("dm.conversation.loadingConversation")}</p>
    {:else if mode === "error"}
      <Button class="self-start" variant="outline" onclick={open}>{$_("dm.conversation.retry")}</Button>
    {/if}
  </div>
{/if}

<style>
  .poke-line {
    display: flex;
    align-items: center;
    gap: .4rem;
    margin: .35rem .75rem;
    font-size: var(--type-small);
    color: var(--muted-foreground);
  }
  .poke-line :global(svg) { flex-shrink: 0; color: var(--info); }
  .poke-line time { margin-inline-start: auto; flex-shrink: 0; font-variant-numeric: tabular-nums; }
</style>
