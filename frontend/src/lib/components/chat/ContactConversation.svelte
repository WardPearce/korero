<script lang="ts">
  import { ArrowLeft, BellRing, ExternalLink, LockKeyhole } from "@lucide/svelte";
  import { tick, untrack } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import IconButton from "#lib/components/IconButton.svelte";
  import LinkedText from "#lib/components/chat/LinkedText.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { directRequest, messageFrom, shortHost, type DirectMessageChange } from "#lib/connection/client";
  import { archiveMessages, markContactKeyChanged, openConversation, rememberSentContact, watchContactMessages, withoutDeleted,
    type ArchiveScope, type ArchivedDirectMessage } from "#lib/chat/direct-archive";
  import { canSendDirect, contactDelivery, contactSession, linkedContact, peerOnline, retainsOffline,
    type ContactRoute, type ContactSession, type DirectContact } from "#lib/chat/contact-routes";
  import { directAttachments, downloadAttachment, sealAttachments, uploadDirectAttachments, type AttachmentRef, type SealedAttachments } from "#lib/chat/chat-attachments";
  import { encodeDirectContent, type DirectCursor, type DirectPacket, type DirectPage } from "#lib/chat/direct-crypto";
  import { createTypingThrottle } from "#lib/chat/typing";
  import { _, t } from "#lib/i18n";
  import { watchPokes, type LoggedPoke } from "#lib/pokes/poke-log";
  import { getPokes, pokeAvailability } from "#lib/pokes/pokes.svelte";
  import { messageTime } from "#lib/time-format";
  import { getWorkspace } from "#lib/workspace";
  import ChatComposer from "./ChatComposer.svelte";
  import ChatMessage from "./ChatMessage.svelte";
  import ContactRouteMenu from "./ContactRouteMenu.svelte";
  import ConversationActions from "./ConversationActions.svelte";
  import FileDropZone from "./FileDropZone.svelte";
  import MessageMedia from "./MessageMedia.svelte";
  import OlderMessages from "./OlderMessages.svelte";
  import RichMessage from "./RichMessage.svelte";
  import SafetyCode from "./SafetyCode.svelte";
  import StickerMessage from "./StickerMessage.svelte";
  import TypingIndicator from "./TypingIndicator.svelte";
  import VirtualTimeline from "./VirtualTimeline.svelte";

  let { contact }: { contact: DirectContact } = $props();
  const workspace = getWorkspace();
  const pageSize = 50;
  type Row = { message: ArchivedDirectMessage; route: ContactRoute };
  type History = { route: ContactRoute; connectionId: string; next?: DirectCursor | null; request?: Promise<void> };
  type Draft = { text: string; html?: string; stickerId?: string; files: readonly File[] };
  type Attempt = { draft: Draft; route: ContactRoute; packet: DirectPacket; sealed?: SealedAttachments };
  const histories = new SvelteMap<string, History>();
  const historyRequests = new Map<string, History>();
  const delivery = $derived(contactDelivery(contact, workspace.contactSessions, workspace.serverOrigin, workspace.contactProofCurrent));
  const destination = $derived(delivery[0]);
  /** The route whose safety code and pokes the header offers: the delivery route, or a server-local contact's only route. */
  const primary = $derived.by(() => {
    if (destination) return { route: destination.route, session: destination.session };
    const route = linkedContact(contact) ? undefined : contact.routes[0];
    const session = route && contactSession(route, workspace.contactSessions);
    return route && session ? { route, session } : undefined;
  });
  const pokes = getPokes();
  const pokeState = $derived(primary ? pokeAvailability(primary.session.snapshot, primary.route.peerId) : "unavailable");
  const pokeWait = $derived(primary ? pokes.cooldown(primary.session.origin) : 0);
  const pokeLabel = $derived(pokeState === "offline" ? $_("dm.conversation.pokeOffline", { name: contact.name })
    : pokeWait ? $_("dm.conversation.pokeWait", { seconds: pokeWait }) : $_("dm.conversation.poke", { name: contact.name }));
  /** Why a server-local contact cannot be messaged, when its server explains it. */
  const unavailableReason = $derived(!primary || linkedContact(contact) ? "dm.contacts.noEligibleServer"
    : !canSendDirect(primary.session) ? "dm.conversation.roleCannotSend"
    : !peerOnline(primary.session, primary.route.peerId) && !retainsOffline(primary.session) ? "dm.conversation.offlineNotRetained"
    : "dm.contacts.noEligibleServer");
  const routeLabels = $derived.by(() => {
    const servers = new Map(contact.routes.map(({ origin }) => [origin, workspace.serverName(origin)]));
    const names = [...servers.values()];
    return new Map([...servers].map(([origin, name]) => [origin,
      names.indexOf(name) === names.lastIndexOf(name) ? name : `${name} (${shortHost(origin)})`]));
  });
  const maxBytes = $derived(Math.max(0, ...delivery.map(({ policy }) => policy.maxBytes)));
  const maxAttachmentBytes = $derived(Math.max(0, ...delivery.map(({ session, policy }) =>
    policy.canAttachFiles ? workspace.attachmentLimitFor(session.origin) : 0)));
  const routeFingerprint = $derived(JSON.stringify(contact.routes.map(({ key, publicKey, legacyConfirmed }) => [key, publicKey, legacyConfirmed])));
  const connectedHistory = $derived(contact.routes.flatMap((route) => {
    const session = contactSession(route, workspace.contactSessions);
    return session?.snapshot.directMessages?.persistent ? [{ route, session }] : [];
  }));
  const historyFingerprint = $derived(JSON.stringify(connectedHistory.map(({ route, session }) => [route.key, session.snapshot.connectionId])));
  let limit = $state(pageSize);
  let archiveMore = $state(false);
  let rows = $state.raw<Row[]>([]);
  let loggedPokes = $state.raw<ReadonlyMap<string, { route: ContactRoute; pokes: LoggedPoke[] }>>(new Map());
  type Item = { kind: "message"; key: string; row: Row; previous?: ArchivedDirectMessage }
    | { kind: "poke"; key: string; poke: LoggedPoke; route: ContactRoute };
  /** Messages with this device's logged pokes between them, oldest first. */
  const timeline = $derived.by(() => {
    // While older messages are unloaded, older pokes would appear out of place above the first message.
    const since = historyMore ? rows[0]?.message.createdAt ?? Infinity : -Infinity;
    const shown = [...loggedPokes.values()].flatMap(({ route, pokes }) => pokes.filter(({ createdAt }) => createdAt >= since)
      .map((poke) => ({ kind: "poke" as const, key: `poke:${route.key}:${poke.key}`, poke, route })))
      .sort((a, b) => a.poke.createdAt - b.poke.createdAt);
    const items: Item[] = [];
    let pokeIndex = 0;
    let previous: Row | undefined;
    for (const row of rows) {
      while (pokeIndex < shown.length && shown[pokeIndex]!.poke.createdAt <= row.message.createdAt) {
        items.push(shown[pokeIndex++]!);
        previous = undefined;
      }
      items.push({ kind: "message", key: row.message.key, row, previous: previous?.route.key === row.route.key ? previous.message : undefined });
      previous = row;
    }
    items.push(...shown.slice(pokeIndex));
    return items;
  });
  let archiveReady = $state(false);
  let error = $state("");
  let link = $state("");
  let busy = $state(false);
  let editing = $state.raw<Row>();
  const editPolicy = $derived(editing && contactSession(editing.route, workspace.contactSessions)?.snapshot.directMessages);
  let retry: Attempt | undefined;
  let view = $state<HTMLDivElement>();
  let timelineView = $state<{ reveal(key: string): Promise<void>; latest(): Promise<void> }>();
  let composer = $state<ReturnType<typeof ChatComposer>>();
  let foundFocus = $state(false);
  const focusedMessage = $derived(workspace.contactFocus);
  const historyMore = $derived(archiveMore || [...histories.values()].some(({ next }) => next !== null));
  const peerTyping = $derived.by(() => {
    const recent = contact.routes.flatMap((route) => {
      const session = contactSession(route, workspace.contactSessions);
      if (!session || !workspace.contactProofCurrent(route, session)) return [];
      return session.typing?.filter(({ accountId, channelId }) => accountId === route.peerId && channelId === undefined) ?? [];
    }).sort((a, b) => b.at - a.at)[0];
    return recent ? [{ accountId: contact.key, displayName: contact.name, at: recent.at }] : [];
  });

  $effect(() => {
    void routeFingerprint;
    const subscription = watchContactMessages(untrack(() => contact.routes), limit).subscribe({
      next: (page) => { rows = page.rows; archiveMore = page.more; archiveReady = true; },
      error: (cause) => { error = messageFrom(cause); archiveReady = true; },
    });
    return () => subscription.unsubscribe();
  });

  $effect(() => {
    void routeFingerprint;
    const routes = untrack(() => contact.routes);
    loggedPokes = new Map();
    const subscriptions = routes.map((route) => watchPokes(route.origin, route.serverId, route.ownerId, route.peerId).subscribe({
      next: (pokes) => { loggedPokes = new Map(loggedPokes).set(route.key, { route, pokes }); },
      error: () => {},
    }));
    return () => { for (const subscription of subscriptions) subscription.unsubscribe(); };
  });

  $effect(() => {
    void historyFingerprint;
    untrack(() => {
      const live = new Set(connectedHistory.map(({ route }) => route.key));
      for (const key of histories.keys()) {
        if (live.has(key)) continue;
        histories.delete(key);
        historyRequests.delete(key);
      }
      for (const { route, session } of connectedHistory) {
        const connectionId = session.snapshot.connectionId;
        if (histories.get(route.key)?.connectionId === connectionId) continue;
        historyRequests.delete(route.key);
        histories.set(route.key, { route, connectionId });
        void loadHistory(route.key).catch(() => {});
      }
    });
  });

  $effect(() => {
    if (!focusedMessage || foundFocus || !archiveReady) return;
    const match = rows.find(({ message, route }) => message.id === focusedMessage.id && route.origin === focusedMessage.origin);
    if (match) {
      foundFocus = true;
      void reveal(match.message.key);
    } else if (archiveMore && (rows[0]?.message.createdAt ?? Infinity) >= focusedMessage.createdAt) {
      untrack(() => { limit += pageSize; });
    }
  });

  async function reveal(key: string) {
    await tick();
    await timelineView?.reveal(key);
    const message = document.getElementById(`chat-message-${key}`);
    if (message && view?.contains(message)) {
      message.tabIndex = -1;
      message.focus({ preventScroll: true });
    }
  }

  function scopeFor(route: ContactRoute, session: ContactSession): ArchiveScope {
    return { origin: route.origin, serverId: route.serverId, ownerId: route.ownerId, connectionId: session.snapshot.connectionId };
  }

  async function loadHistory(key: string) {
    const history = histories.get(key);
    if (!history || history.next === null) return;
    if (historyRequests.has(key)) return historyRequests.get(key)?.request;
    const { route, connectionId, next } = history;
    const session = contactSession(route, workspace.contactSessions);
    if (!session || session.snapshot.connectionId !== connectionId) return;
    const scope = scopeFor(route, session);
    const changes: DirectMessageChange[] = [];
    const stop = workspace.watchDirectChanges(route.origin, connectionId, (change) => changes.push(change));
    const pending = { ...history };
    historyRequests.set(key, pending);
    const request = (async () => {
      try {
        const page = await directRequest<DirectPage>(connectionId, "direct.history", { accountId: route.peerId, before: next });
        if (historyRequests.get(key) !== pending || workspace.identity?.publicKey !== route.identity) return;
        const related = page.messages.filter(({ senderId, recipientId }) =>
          (senderId === route.peerId && recipientId === route.ownerId) || (senderId === route.ownerId && recipientId === route.peerId));
        await archiveMessages(scope, withoutDeleted(related, changes), { expectedKey: route.publicKey });
        if (historyRequests.get(key) === pending) histories.set(key, { route, connectionId, next: page.next });
      } finally {
        stop();
        if (historyRequests.get(key) === pending) historyRequests.delete(key);
      }
    })();
    pending.request = request;
    await request;
  }

  async function loadOlder() {
    const available = [...histories.keys()].filter((key) => histories.get(key)?.next !== null);
    if (!archiveMore && !available.length) return false;
    await Promise.all(available.map(loadHistory));
    limit += pageSize;
    return true;
  }

  async function openRoute(route: ContactRoute, session: ContactSession) {
    const scope = scopeFor(route, session);
    const opened = await openConversation(scope, route.peerId, true);
    // A server-local route has no key before its first message. The archive and safety-code pin still check it.
    if (route.publicKey && opened.peer.publicKey !== route.publicKey) {
      void markContactKeyChanged(route).catch(() => {});
      throw new Error(t("errors.contactIdentityChanged"));
    }
    return { scope, ...opened };
  }

  function sameDraft(a: Draft, b: Draft) {
    return a.text === b.text && a.html === b.html && a.stickerId === b.stickerId && a.files.length === b.files.length &&
      a.files.every((file, index) => file === b.files[index]);
  }

  async function send(text: string, html?: string, stickerId?: string, files: File[] = []) {
    if (busy || contact.blocked || (!text && !stickerId && !files.length)) return false;
    busy = true;
    error = "";
    const draft = { text, html, stickerId, files };
    try {
      const prior = retry && sameDraft(retry.draft, draft) ? retry : undefined;
      const sealed = prior?.sealed ?? (files.length ? await sealAttachments(files) : undefined);
      const content = encodeDirectContent(text, html, stickerId, sealed?.attachments);
      const bytes = new TextEncoder().encode(content).length;
      const assetIds = Array.from((html ?? "").matchAll(/\bdata-emoji="([a-f0-9-]{36})"/gi), (match) => match[1]);
      if (stickerId) assetIds.push(stickerId);
      const choices = delivery.filter(({ route, session, policy }) => {
        if (prior && prior.route.key !== route.key) return false;
        if (bytes > policy.maxBytes || (files.length && (!policy.canAttachFiles ||
          files.some((file) => file.size > workspace.attachmentLimitFor(session.origin))))) return false;
        const catalog = workspace.customEmojisFor(session.origin);
        return assetIds.every((id) => catalog.some((item) => item.id === id));
      });
      let unavailable: unknown;
      for (const { route, session } of choices) {
        let opened: Awaited<ReturnType<typeof openRoute>>;
        let packet: DirectPacket;
        try {
          opened = await openRoute(route, session);
          packet = prior?.packet ?? await opened.conversation.encrypt(content);
        } catch (cause) {
          unavailable = cause;
          continue;
        }
        // Once a request is dispatched its outcome can be uncertain. An identical retry stays on this server.
        if (!delivery.some((choice) => choice.route.key === route.key && choice.session.snapshot.connectionId === opened.scope.connectionId)) continue;
        retry = { draft, route, packet, sealed };
        if (sealed) await uploadDirectAttachments(route.origin, opened.scope.connectionId, packet, sealed.data);
        else await directRequest(opened.scope.connectionId, "direct.send", packet);
        void rememberSentContact(opened.scope, route.identity, opened.peer).catch(() => {});
        retry = undefined;
        await timelineView?.latest();
        return true;
      }
      throw unavailable ?? new Error(t(prior ? "dm.contacts.retrySameServer" : "dm.contacts.noEligibleServer"));
    } catch (cause) {
      error = messageFrom(cause);
      return false;
    } finally { busy = false; }
  }

  async function edit(text: string, html?: string) {
    const row = editing;
    const session = row && contactSession(row.route, workspace.contactSessions);
    if (!row || !session || busy || contact.blocked) return false;
    busy = true;
    error = "";
    try {
      const { scope, conversation } = await openRoute(row.route, session);
      const content = encodeDirectContent(text, html, undefined, row.message.attachments);
      const max = session.snapshot.directMessages!.maxBytes;
      if (new TextEncoder().encode(content).length > max) throw new Error(t("dm.conversation.tooLong", { bytes: max }));
      await directRequest(scope.connectionId, "direct.edit", await conversation.encrypt(content, row.message.id));
      editing = undefined;
      return true;
    } catch (cause) {
      error = messageFrom(cause);
      return false;
    } finally { busy = false; }
  }

  async function remove(row: Row) {
    const session = contactSession(row.route, workspace.contactSessions);
    if (!session) throw new Error(t("dm.contacts.noEligibleServer"));
    const { scope } = await openRoute(row.route, session);
    await directRequest(scope.connectionId, "direct.delete", { accountId: row.route.peerId, id: row.message.id });
  }

  function showLink(url: string) { link = url; }

  async function download(file: AttachmentRef) {
    try { await downloadAttachment(file); }
    catch (cause) { error = messageFrom(cause); }
  }

  const typing = createTypingThrottle(() => {
    const target = destination;
    if (target?.online) workspace.sendTyping({ accountId: target.route.peerId }, target.session.origin);
  });
</script>

<header class="workspace-header">
  <IconButton label={$_("dm.contacts.back")} onclick={workspace.closeContact}><ArrowLeft size={18} aria-hidden="true" /></IconButton>
  <div class="min-w-0 flex-1">
    <h2 class="truncate">{contact.name}</h2>
  </div>
  <div class="header-tools">
  {#if pokeState !== "unavailable" && primary && !contact.blocked}
    {@const { route, session } = primary}
    <!-- The wrapper keeps the explanation visible on hover while the button is disabled. -->
    <Tooltip text={pokeLabel}>{#snippet child({ props })}
    <span {...props}>
      <IconButton label={pokeLabel} tooltip={false} disabled={pokeState !== "available" || pokeWait > 0}
        onclick={() => workspace.showPoke({ accountId: route.peerId, displayName: contact.name }, session.origin)}>
        <BellRing size={18} aria-hidden="true" />
      </IconButton>
    </span>
    {/snippet}</Tooltip>
  {/if}
  {#if primary}
    {#key primary.route.key}<SafetyCode route={primary.route} session={primary.session} name={contact.name} />{/key}
  {/if}
  {#if linkedContact(contact)}<ContactRouteMenu routes={contact.routes} {delivery} labels={routeLabels} />{/if}
  <ConversationActions {contact} />
  </div>
</header>

<FileDropZone class="workspace chat-workspace" aria-label={$_("dm.conversation.label")}
  label={$_("dm.conversation.dropFiles", { name: contact.name })}
  accepts={() => composer?.acceptsFiles() ?? false} ondropfiles={(files) => composer?.dropFiles(files)}>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (Scrollable history needs a keyboard entry point.) -->
  <div class="chat-log" data-timeline tabindex="0" bind:this={view} role="log" aria-label={$_("dm.conversation.log")}>
    <OlderMessages viewport={view} available={archiveReady && historyMore} load={loadOlder} />
    {#if timeline.length}
      <VirtualTimeline bind:this={timelineView} viewport={view} items={timeline} keyFor={(item) => item.key}>
        {#snippet row(entry)}
          {#if entry.kind === "poke"}
            {@const poke = entry.poke}
            {@const pokeText = $_(poke.direction === "sent" ? "dm.conversation.youPoked" : "dm.conversation.pokedYou", { name: contact.name })}
            <p class="poke-line">
              <BellRing size={14} aria-hidden="true" />
              <span class="min-w-0 wrap-anywhere">
                {#if poke.message}
                  <!-- The message goes in as a marker so its links stay clickable inside the translated wording. -->
                  {@const [before, after = ""] = $_("dm.conversation.pokeMessage", { text: pokeText, message: "\u0000" }).split("\u0000")}
                  {before}<LinkedText text={poke.message} onlink={showLink} />{after}
                {:else}{pokeText}{/if}
              </span>
              <time datetime={new Date(poke.createdAt).toISOString()}>{$messageTime.format(poke.createdAt)}</time>
            </p>
          {:else}
          {@const item = entry.row}
          {@const { message, route } = item}
          {@const session = contactSession(route, workspace.contactSessions)}
          {@const own = message.senderId === route.ownerId}
          {@const previous = entry.previous}
          <ChatMessage {message} {previous} name={own ? session?.snapshot.account.displayName ?? workspace.identity?.username ?? "" : contact.name}
            serverName={linkedContact(contact) ? routeLabels.get(route.origin) : undefined}
            messageId={message.key} showProfilePicture={false} highlighted={focusedMessage?.id === message.id && focusedMessage.origin === route.origin}
            editing={editing?.message.key === message.key} speechText={message.stickerId ? undefined : message.text}
            onedit={own && !contact.blocked && session?.snapshot.directMessages?.canSend && !message.stickerId ? () => { editing = item; } : undefined}
            ondelete={own && session ? () => remove(item) : undefined}>
            {#if message.stickerId}
              <StickerMessage stickerId={message.stickerId} origin={route.origin} />
            {:else}
              <RichMessage text={message.text} html={message.html} edited={message.editedAt} origin={route.origin} onlink={showLink} />
            {/if}
            <MessageMedia text={message.text} html={message.html} origin={route.origin} onlink={showLink}
              attachments={message.attachments?.length ? {
                source: directAttachments(route.origin, session?.snapshot.connectionId ?? "", message.id, message.attachments),
                names: message.attachments.map(({ name }) => name), disabled: !session, ondownload: (file) => void download(file),
              } : undefined} />
          </ChatMessage>
          {/if}
        {/snippet}
      </VirtualTimeline>
    {:else}
      <div class="chat-empty"><LockKeyhole size={23} aria-hidden="true" />
        <p>{archiveReady ? $_("dm.conversation.empty") : $_("dm.conversation.loadingMessages")}</p>
      </div>
    {/if}
  </div>
  {#if error}<p class="form-error px-3" role="alert">{error}</p>{/if}
  {#if contact.blocked}
    <p class="px-3 text-sm text-muted-foreground">{$_("dm.contacts.blockedHint", { name: contact.name })}</p>
  {:else if !destination}
    <p class="px-3 text-sm text-muted-foreground">{$_(unavailableReason)}</p>
  {:else if !destination.online}
    <p class="px-3 text-sm text-muted-foreground">{$_("dm.conversation.offlineQueued")}</p>
  {/if}
  <TypingIndicator target={{ accountId: contact.key }} received={contact.blocked ? [] : peerTyping} />
  <ChatComposer bind:this={composer} enabled={!contact.blocked && (editing ? Boolean(editPolicy) : Boolean(destination))}
    direct={{ busy, maxBytes: editPolicy?.maxBytes ?? maxBytes, maxAttachmentBytes, canAttach: maxAttachmentBytes > 0, origin: editing?.route.origin ?? destination?.route.origin, send }}
    autofocus={!focusedMessage} editing={editing ? { id: editing.message.id, text: editing.message.text, html: editing.message.html, attachment: Boolean(editing.message.attachments?.length) } : undefined}
    oncanceledit={() => { editing = undefined; }} onsaveedit={edit} ontyping={typing} />
</FileDropZone>

<Modal bind:open={() => Boolean(link), (open) => { if (!open) link = ""; }} title={$_("dm.conversation.externalTitle")}
  description={$_("dm.conversation.externalDescription")}>
  {#snippet icon()}<ExternalLink size={20} aria-hidden="true" />{/snippet}
  <div class="key-display mb-3"><code dir="ltr">{link}</code></div>
  <div class="dialog-actions">
    <Button variant="outline" onclick={() => { link = ""; }}>{$_("common.back")}</Button>
    <Button onclick={() => { window.open(link, "_blank", "noopener,noreferrer"); link = ""; }}>{$_("dm.conversation.openInBrowser")}</Button>
  </div>
</Modal>


<style>
  .header-tools { display: flex; flex: 0 1 auto; align-items: center; gap: .375rem; min-width: 0; }
  .header-tools > :global(*) { flex-shrink: 0; }
  .header-tools > :global(.route-trigger) { flex-shrink: 1; }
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
