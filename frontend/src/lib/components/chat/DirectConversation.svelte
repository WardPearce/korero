<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { ArrowLeft, BellRing, ExternalLink, LockKeyhole } from "@lucide/svelte";
  import { onMount, tick, untrack } from "svelte";
  import ChatMessage from "./ChatMessage.svelte";
  import ChatComposer from "./ChatComposer.svelte";
  import MessageMedia from "./MessageMedia.svelte";
  import FileDropZone from "./FileDropZone.svelte";
  import { directAttachments, downloadAttachment, sealAttachments, uploadDirectAttachments, type AttachmentRef, type SealedAttachments } from "#lib/chat/chat-attachments";
  import TypingIndicator from "./TypingIndicator.svelte";
  import { createTypingThrottle } from "#lib/chat/typing";
  import VirtualTimeline from "./VirtualTimeline.svelte";
  import StickerMessage from "./StickerMessage.svelte";
  import RichMessage from "./RichMessage.svelte";
  import ConversationActions from "./ConversationActions.svelte";
  import OlderMessages from "./OlderMessages.svelte";
  import IconButton from "#lib/components/IconButton.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import LinkedText from "#lib/components/chat/LinkedText.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import { directRequest, isSameDirectMessage, messageFrom, type DirectMessage, type DirectMessageChange,
    type DirectMessageReference } from "#lib/connection/client";
  import { archiveMessages, openConversation, readConversationPage, rememberSentContact, watchConversationRange, watchConversationTail, withoutDeleted,
    type ArchiveCursor, type ArchivedDirectMessage, type OpenedConversation } from "#lib/chat/direct-archive";
  import { encodeDirectContent, type DirectAttachment, type DirectCursor, type DirectPacket, type DirectPage, type DirectPeer } from "#lib/chat/direct-crypto";
  import { preferences } from "#lib/preferences";
  import { getWorkspace } from "#lib/workspace";
  import { watchPokes, type LoggedPoke } from "#lib/pokes/poke-log";
  import { getPokes, pokeAvailability } from "#lib/pokes/pokes.svelte";
  import { _, t } from "#lib/i18n";
  import { messageTime } from "#lib/time-format";
  import { getIdentity } from "#lib/identity/identity";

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
  let peer = $state.raw<DirectPeer>();
  const peerName = $derived(peer?.displayName ?? $_("dm.conversation.contact"));
  const contact = $derived(workspace.contactForPeer(accountId, peerName));
  const canSendDirectMessages = $derived(!contact?.blocked && (policy.canSend ?? snapshot.serverPermissions.includes("text")));
  const canSend = $derived(canSendDirectMessages && (online || policy.persistent || policy.offlineDelivery === true));
  const canAttach = $derived(policy.canAttachFiles === true);
  /** Throttles typing pings separately for each conversation. They are only sent while the partner is online. */
  const pingTyping = $derived.by(() => {
    const partner = accountId;
    return createTypingThrottle(() => workspace.sendTyping({ accountId: partner }));
  });
  let conversation = $state.raw<OpenedConversation["conversation"]>();
  let mode = $state<"loading" | "unverified" | "verified" | "error">("loading");
  let pinKey = "";
  let verificationOpen = $state(false);
  let confirmation = $state("");
  let verificationError = $state("");
  let verificationPending = $state(false);
  type Draft = { text: string; html?: string; stickerId?: string; files: readonly File[] };
  /** The last draft that failed to send, encrypted once so a retry sends the same packet and files. */
  let retry: { draft: Draft; packet: DirectPacket; sealed?: SealedAttachments } | undefined;
  let externalUrl = $state("");
  let pending = $state(false);
  let error = $state("");
  /** The sent message loaded into the composer for editing. */
  let editing = $state.raw<{ message: DirectMessageReference; text: string; html?: string; attachments?: DirectAttachment[] } | null>(null);
  let historyLoaded = $state(false);
  let historyReady = $state(false);
  let changesDuringHistory: DirectMessageChange[] | undefined;
  let next = $state.raw<DirectCursor | null>(null);
  let list = $state<HTMLDivElement>();
  let timelineView = $state<{ latest(): Promise<void>; reveal(key: string): Promise<void> }>();
  let stopArchive: (() => void) | undefined;
  let active = true;
  let recent = $state.raw<ArchivedDirectMessage[]>([]);
  let pages = $state.raw<ReadonlyMap<string, ArchivedDirectMessage[]>>(new Map());
  const stopPages: (() => void)[] = [];
  let tailFloor: ArchiveCursor | undefined;
  let historyFloor: ArchiveCursor | undefined;
  let archiveHasOlder = $state(false);
  let archiveReady = $state(false);
  /** Packets that failed verification or decryption. They are shown but never archived. */
  let failed = $state.raw<DirectMessage[]>([]);
  let highlighted = $state<string | null>(null);
  let composer = $state<ReturnType<typeof ChatComposer>>();
  const ownId = $derived(snapshot.account.id);
  // The conversation belongs to the session it opened in. A reconnect remounts it.
  const scope = untrack(() => ({ origin: workspace.serverOrigin, serverId: workspace.serverId, ownerId: snapshot.account.id, connectionId: snapshot.connectionId }));
  const safetyCode = $derived(conversation?.safetyCode.match(/.{4}/g)?.join(" ") ?? "");
  type Entry = { message: DirectMessageReference & { createdAt: number; editedAt?: number | null }; content?: ArchivedDirectMessage };
  const messages = $derived.by(() => {
    const entries = new Map<string, Entry>();
    for (const message of failed) entries.set(messageKey(message), { message });
    for (const page of pages.values()) {
      for (const content of page) entries.set(messageKey(content), { message: content, content });
    }
    for (const content of recent) entries.set(messageKey(content), { message: content, content });
    return [...entries.values()].sort((a, b) => a.message.createdAt - b.message.createdAt || a.message.id.localeCompare(b.message.id));
  });
  const hasOlder = $derived(Boolean(next) || archiveHasOlder);
  const pokes = getPokes();
  let loggedPokes = $state.raw<LoggedPoke[]>([]);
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
    const subscription = watchPokes(scope.origin, scope.serverId, scope.ownerId, accountId).subscribe({
      next: (value) => { loggedPokes = value; },
      error: () => { loggedPokes = []; },
    });
    return () => subscription.unsubscribe();
  });

  onMount(() => {
    const unwatch = workspace.watchDirectChanges(scope.origin, scope.connectionId, (change) => {
      if (!isInConversation(change.message, scope.ownerId)) return;
      changesDuringHistory?.push(change);
      if (change.type === "delete") failed = failed.filter((message) => !isSameDirectMessage(message, change.message));
    });
    void open();
    return () => {
      active = false;
      stopArchive?.();
      for (const stop of stopPages) stop();
      unwatch();
    };
  });

  function cursor({ createdAt, key }: ArchivedDirectMessage): ArchiveCursor {
    return { createdAt, key };
  }

  function watchPage(from: ArchiveCursor, before: ArchiveCursor, rows: ArchivedDirectMessage[]) {
    pages = new Map(pages).set(from.key, rows);
    const subscription = watchConversationRange(scope, accountId, { from, before }).subscribe({
      next: (messages) => { pages = new Map(pages).set(from.key, messages); },
      error: (cause) => { error = messageFrom(cause); },
    });
    stopPages.push(() => subscription.unsubscribe());
  }

  function readArchive() {
    stopArchive?.();
    if (!active) return Promise.resolve();
    return new Promise<void>((resolve, reject) => {
      const floor = tailFloor;
      const failed = (cause: unknown) => { archiveReady = false; reject(cause); };
      const subscription = floor
        ? watchConversationRange(scope, accountId, { from: floor }, pageSize * 2).subscribe({
          next: (rows) => {
            recent = rows;
            archiveReady = true;
            resolve();
            if (rows.length === pageSize * 2) {
              // Freeze one page so later messages don't reread the historical range.
              tailFloor = cursor(rows[pageSize]!);
              watchPage(floor, tailFloor, rows.slice(0, pageSize));
              void readArchive().catch((cause) => { error = messageFrom(cause); });
            }
          },
          error: failed,
        })
        : watchConversationTail(scope, accountId, pageSize).subscribe({
          next: (page) => {
            recent = page.messages;
            archiveHasOlder = page.more;
            archiveReady = true;
            resolve();
          },
          error: failed,
        });
      stopArchive = () => { subscription.unsubscribe(); resolve(); };
    });
  }

  async function readOlderArchive() {
    const before = historyFloor ?? (recent[0] && cursor(recent[0]));
    if (!before) return false;
    // Once a historical page is open, keep the tail contiguous as new messages arrive.
    if (!tailFloor) {
      tailFloor = historyFloor = before;
      await readArchive();
    }
    const page = await readConversationPage(scope, accountId, pageSize, before);
    if (!active) return false;
    archiveHasOlder = page.more;
    if (!page.messages.length) return false;
    historyFloor = cursor(page.messages[0]!);
    watchPage(historyFloor, before, page.messages);
    return true;
  }

  const sessionDirectMessages = $derived(workspace.view.directMessages);

  $effect(() => {
    // The workspace archives live packets too. This pass only finds the ones that fail to verify.
    const live = (sessionDirectMessages ?? []).filter((message) => isInConversation(message, ownId));
    if (!conversation || !live.length || contact?.blocked) return;
    void archiveMessages(scope, live, { live: true }).then(({ failed }) => addFailed(failed));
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

  async function scrollToBottom() {
    await tick();
    await timelineView?.latest();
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
    highlighted = target.id;
    await readArchive();
    while (active && archiveHasOlder && !messages.some(({ message }) => message.id === target.id) &&
      (historyFloor?.createdAt ?? recent[0]?.createdAt ?? -Infinity) >= target.createdAt) {
      if (!await readOlderArchive()) break;
    }
    await tick();
    const item = timeline.find((item) => item.kind === "message" && item.entry.message.id === target.id);
    if (!item) return;
    await timelineView?.reveal(item.key);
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
      addFailed((await archiveMessages(scope, withoutDeleted(page.messages, changesDuringHistory))).failed);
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
    // Fetch from the server only once the archive has nothing older to show.
    if (next && !archiveHasOlder) await loadHistory(next);
    return readOlderArchive();
  }

  function confirmLink(url: string) {
    externalUrl = url;
  }

  function openLink() {
    window.open(externalUrl, "_blank", "noopener,noreferrer");
    externalUrl = "";
  }

  async function downloadFile(file: AttachmentRef) {
    error = "";
    try {
      await downloadAttachment(file);
    } catch (cause) {
      error = messageFrom(cause);
    }
  }

  function fits(content: string) {
    return new TextEncoder().encode(content).length <= policy.maxBytes;
  }

  async function edit(message: DirectMessageReference, text: string, html?: string, attachments?: DirectAttachment[]) {
    if (!conversation || !canSend || pending) return false;
    // The files stay; only the text changes.
    const content = encodeDirectContent(text, html, undefined, attachments);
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

  function sameDraft(a: Draft, b: Draft) {
    return a.text === b.text && a.html === b.html && a.stickerId === b.stickerId &&
      a.files.length === b.files.length && a.files.every((file, index) => file === b.files[index]);
  }

  async function send(text: string, html?: string, stickerId?: string, files: File[] = []) {
    if ((mode !== "verified" && mode !== "unverified") || !conversation || !canSend || pending || (!text && !stickerId && !files.length)) return false;
    if (files.length && !canAttach) return false;
    const draft: Draft = { text, html, stickerId, files };
    if (!files.length && !fits(encodeDirectContent(text, html, stickerId))) {
      error = t("dm.conversation.tooLong", { bytes: policy.maxBytes });
      return false;
    }
    pending = true;
    error = "";
    const identity = getIdentity()?.publicKey;
    const recipient = peer;
    try {
      let prepared = retry && sameDraft(retry.draft, draft) ? retry : undefined;
      if (!prepared) {
        const sealed = files.length ? await sealAttachments(files) : undefined;
        const content = encodeDirectContent(text, html, stickerId, sealed?.attachments);
        if (!fits(content)) {
          error = t("dm.conversation.tooLong", { bytes: policy.maxBytes });
          return false;
        }
        prepared = { draft, packet: await conversation.encrypt(content), sealed };
        retry = prepared;
      }
      if (prepared.sealed) await uploadDirectAttachments(workspace.serverOrigin, scope.connectionId, prepared.packet, prepared.sealed.data);
      else await directRequest(scope.connectionId, "direct.send", prepared.packet);
      if (identity && recipient) void rememberSentContact(scope, identity, recipient).catch(() => {});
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
  {#if pokeState !== "unavailable" && !contact?.blocked}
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
  {#if contact}<ConversationActions {contact} />{/if}
</header>

{#if (mode === "verified" || mode === "unverified") && conversation}
  <FileDropZone class="workspace chat-workspace" aria-label={$_("dm.conversation.label")}
    label={$_("dm.conversation.dropFiles", { name: peerName })}
    accepts={() => composer?.acceptsFiles() ?? false} ondropfiles={(files) => composer?.dropFiles(files)}>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (Scrollable history needs a keyboard entry point.) -->
    <div class="chat-log" data-timeline tabindex="0" bind:this={list} role="log" aria-label={$_("dm.conversation.log")}>
      {#if historyReady}
        <OlderMessages viewport={list} available={hasOlder || !archiveReady || (policy.persistent && !historyLoaded)} load={loadOlder} />
      {/if}
      {#if timeline.length}
        <VirtualTimeline bind:this={timelineView} viewport={list} items={timeline} keyFor={(item) => item.key}>
          {#snippet row(item)}
            {#if item.kind === "poke"}
              {@const poke = item.poke}
              {@const pokeText = $_(poke.direction === "sent" ? "dm.conversation.youPoked" : "dm.conversation.pokedYou", { name: peerName })}
              <p class="poke-line">
                <BellRing size={14} aria-hidden="true" />
                <span class="min-w-0 wrap-anywhere">
                  {#if poke.message}
                    <!-- The message goes in as a marker so its links stay clickable inside the translated wording. -->
                    {@const [before, after = ""] = $_("dm.conversation.pokeMessage", { text: pokeText, message: "\u0000" }).split("\u0000")}
                    {before}<LinkedText text={poke.message} onlink={confirmLink} />{after}
                  {:else}{pokeText}{/if}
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
                editing={editing?.message.id === message.id} speechText={content.stickerId ? undefined : content.text}
                onedit={own && canSendDirectMessages && !content.stickerId
                  ? () => { editing = { message, text: content.text, html: content.html, attachments: content.attachments }; } : undefined}
                ondelete={own ? () => remove(message) : undefined}>
                {#if content.stickerId}
                  <StickerMessage stickerId={content.stickerId} />
                {:else}
                  <RichMessage text={content.text} html={content.html} edited={message.editedAt} onlink={confirmLink} />
                {/if}
                <MessageMedia text={content.text} html={content.html} origin={workspace.serverOrigin} onlink={confirmLink}
                  attachments={content.attachments?.length ? {
                    source: directAttachments(workspace.serverOrigin, scope.connectionId, message.id, content.attachments),
                    names: content.attachments.map(({ name }) => name),
                    disabled: false,
                    ondownload: (file) => void downloadFile(file),
                  } : undefined} />
              </ChatMessage>
            {:else}
              <ChatMessage {message} {previous} {name} messageId={message.id} ondelete={own ? () => remove(message) : undefined}>
                <p class="form-error">{$_("dm.conversation.undecryptable")}</p>
              </ChatMessage>
            {/if}
            {/if}
          {/snippet}
        </VirtualTimeline>
      {:else}
        <div class="chat-empty">
          <LockKeyhole size={23} />
          <p>{!historyReady ? $_("dm.conversation.loadingMessages") : $_("dm.conversation.empty")}</p>
        </div>
      {/if}
    </div>
    {#if error}<p class="form-error px-3" role="alert">{error}</p>{/if}
    {#if contact?.blocked}
      <p class="px-3 text-sm text-muted-foreground">{$_("dm.contacts.blockedHint", { name: peerName })}</p>
    {:else if !canSendDirectMessages}
      <p class="px-3 text-sm text-muted-foreground">{$_("dm.conversation.roleCannotSend")}</p>
    {:else if !online && !policy.persistent && !policy.offlineDelivery}
      <p class="px-3 text-sm text-muted-foreground">{$_("dm.conversation.offlineNotRetained")}</p>
    {:else if !online}
      <p class="px-3 text-sm text-muted-foreground">{$_("dm.conversation.offlineQueued")}</p>
    {/if}
    <TypingIndicator target={{ accountId }} received={contact?.blocked ? [] : undefined} />
    <ChatComposer bind:this={composer} enabled={canSend} direct={{ busy: pending, maxBytes: policy.maxBytes, canAttach, send }} autofocus={!focus}
      editing={editing ? { id: editing.message.id, text: editing.text, html: editing.html, attachment: Boolean(editing.attachments?.length) } : undefined}
      oncanceledit={() => { editing = null; }}
      onsaveedit={(text, html) => editing ? edit(editing.message, text, html, editing.attachments) : Promise.resolve(false)}
      ontyping={canSend && online ? pingTyping : undefined} />
  </FileDropZone>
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
