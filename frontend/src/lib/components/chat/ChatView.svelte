<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { _, locale } from "#lib/i18n";
  import { messageTime, timeOptions } from "#lib/time-format";
  import { ChevronRight, CircleAlert, Headphones, LayoutGrid, Megaphone, MessageCircle, Paperclip, Pencil, PhoneOff, Pin, Search, X } from "@lucide/svelte";
  import { tick } from "svelte";
  import ChatComposer from "#lib/components/chat/ChatComposer.svelte";
  import TypingIndicator from "#lib/components/chat/TypingIndicator.svelte";
  import { createTypingThrottle } from "#lib/chat/typing";
  import ChatMessage from "#lib/components/chat/ChatMessage.svelte";
  import StickerMessage from "./StickerMessage.svelte";
  import RichMessage from "#lib/components/chat/RichMessage.svelte";
  import MentionCard, { type MentionCardData } from "./MentionCard.svelte";
  import OlderMessages from "./OlderMessages.svelte";
  import MessageMedia from "./MessageMedia.svelte";
  import FileDropZone from "./FileDropZone.svelte";
  import VirtualTimeline from "./VirtualTimeline.svelte";
  import Avatar from "#lib/components/Avatar.svelte";
  import IconButton from "#lib/components/IconButton.svelte";
  import CallView from "#lib/components/media/CallView.svelte";
  import { Button, buttonVariants } from "#lib/components/ui/button/index.js";
  import * as Popover from "#lib/components/ui/popover/index.js";
  import { channelAttachments, downloadAttachment } from "#lib/chat/chat-attachments";
  import { channelMessageContext, channelPins, channelSearch, loadOlderChannelMessages, messageFrom, type Channel, type Message, type MessageSearchPage,
    type PinCursor, type PinnedMessagePage, type SearchCursor } from "#lib/connection/client";
  import { Input } from "#lib/components/ui/input/index.js";
  import { matchParts } from "#lib/chat/search-highlight";
  import { mentionsMe, type MentionKind, type MessageMentions } from "#lib/chat/mentions";
  import { heldRoles, roleName } from "#lib/roles";
  import { desktopApp, voiceApp } from "#lib/connection/platform";
  import { playUiSound } from "#lib/ui-sounds";
  import { getWorkspace } from "#lib/workspace";

  let { onjoin, onedit }: {
    onjoin: (channel: Channel) => void;
    onedit: (channel: Channel) => void;
  } = $props();

  const workspace = getWorkspace();
  const isDesktop = desktopApp();
  const voiceAvailable = voiceApp();
  const { run } = workspace;
  let composer = $state<ReturnType<typeof ChatComposer>>();
  const view = $derived(workspace.view);
  const pending = $derived(workspace.pending);
  const actionError = $derived(workspace.actionError);
  let messageList = $state<HTMLDivElement>();
  let timelineView = $state<{ latest(): Promise<void>; reveal(key: string): Promise<void> }>();
  let lastChatChannel: string | undefined;
  let knownMessageIds = new Set<string>();
  let initializedMessages = false;

  let snapshot = $derived(view.snapshot);
  let me = $derived(snapshot?.account);
  let online = $derived(view.phase === "online");
  let activeChannel = $derived(snapshot?.channels.find((channel) => channel.id === snapshot?.channelId));
  let currentChannel = $derived(snapshot?.channels.find((channel) => channel.id === workspace.selectedChannelId) ?? activeChannel ?? snapshot?.channels[0]);
  let isInRoom = $derived(Boolean(currentChannel && activeChannel?.id === currentChannel.id));
  // Servers without `canChat` only allow chat in the joined channel.
  let outsideChat = $derived(currentChannel?.canChat !== undefined);
  let canRead = $derived(online && (currentChannel?.canChat ?? isInRoom));
  let canChat = $derived(online && (currentChannel?.canChat ?? (isInRoom && snapshot?.canSendText !== false)));
  const origin = $derived(workspace.serverOrigin);
  const connectionId = $derived(snapshot?.connectionId);
  const channelId = $derived(currentChannel?.id);
  const joinedCallKey = $derived((isDesktop || (voiceAvailable && activeChannel?.e2ee)) && online && isInRoom ? `${origin}/${connectionId}/${channelId}` : "");
  // Reset the local view choice when the channel or call changes.
  let inlineCall = $derived.by(() => { void joinedCallKey; return false; });
  const showingCall = $derived(inlineCall && Boolean(joinedCallKey) && !workspace.callPopoutOpen);
  const sessionMessages = $derived(view.messages);
  const messages = $derived(channelId ? sessionMessages.filter((message) => message.channelId === channelId) : []);
  /** Throttles typing pings separately for each channel. */
  const pingTyping = $derived.by(() => {
    const id = channelId;
    return id ? createTypingThrottle(() => workspace.sendTyping({ channelId: id })) : undefined;
  });
  const supportsPins = $derived(currentChannel?.messagePins === true);
  const supportsSearch = $derived(currentChannel?.messageSearch === true);
  const chatScope = $derived(canRead && (supportsPins || supportsSearch) && connectionId && channelId
    ? { origin, connectionId, channelId } : null);
  type ChatScope = NonNullable<typeof chatScope>;
  const revision = $derived(channelId ? view.messageRevisions?.[channelId] ?? 0 : 0);
  let pinsFor = $state.raw<ChatScope | null>(null);
  const pinsOpen = $derived(chatScope !== null && pinsFor === chatScope);
  let pinPage = $state.raw<PinnedMessagePage | null>(null);
  let pinError = $state("");
  let loadingPins = $state(false);
  let jumpingTo = $state<string | null>(null);
  let pinRequest = 0;
  let searchFor = $state.raw<ChatScope | null>(null);
  const searchOpen = $derived(chatScope !== null && searchFor === chatScope);
  let searchQuery = $state("");
  let searchedQuery = $state("");
  let searchPage = $state.raw<MessageSearchPage | null>(null);
  let searchError = $state("");
  let searching = $state(false);
  let searchRequest = 0;
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let history = $state.raw<{ scope: ChatScope; messageId: string; messages: Message[]; revision: number } | null>(null);
  const showingHistory = $derived(history !== null && history.scope === chatScope);
  const displayedMessages = $derived(showingHistory && history ? history.messages : messages);
  let highlight = $state.raw<{ scope: ChatScope; messageId: string } | null>(null);
  let replying = $state.raw<{ channelId: string; id: string; name: string; text: string } | null>(null);
  const replyDraft = $derived(replying && replying.channelId === currentChannel?.id ? replying : undefined);
  let editingMessage = $state.raw<{ channelId: string; id: string; text: string; html?: string; attachment: boolean } | null>(null);
  const editDraft = $derived(editingMessage && editingMessage.channelId === currentChannel?.id ? editingMessage : undefined);
  const myRoles = $derived(me?.roles ?? (me?.role ? [me.role] : []));
  const canReact = $derived(canChat && currentChannel?.messageReactions === true);
  let unavailableHint = $derived(!outsideChat ? $_("chat.view.joinToRead")
    : currentChannel?.passwordRequired && !isInRoom ? $_("chat.view.joinProtected")
    : $_("chat.view.noAccess"));

  $effect(() => {
    const connectionId = snapshot?.connectionId;
    if (!online || !connectionId || !currentChannel || !outsideChat) return;
    workspace.viewChannel(connectionId, currentChannel.canChat ? currentChannel.id : null);
  });

  $effect.pre(() => {
    const channel = channelId && `${origin}/${connectionId}/${channelId}`;
    const channelChanged = channel !== lastChatChannel;
    lastChatChannel = channel;
    const latestId = messages.at(-1)?.id;
    if (initializedMessages && !channelChanged && canRead) {
      // History arrives in bulk after switching channels. Only a single fresh arrival is a new message.
      const arrivals = messages.filter(({ id }) => !knownMessageIds.has(id));
      const latest = arrivals[0];
      // Mentions have their own sound, played for every channel.
      if (arrivals.length === 1 && latest.id === latestId && latest.senderId !== me?.id && Date.now() - latest.createdAt < 15000 &&
        !mentionsMe(latest, me?.id, myRoles)) {
        playUiSound("message");
      }
    }
    knownMessageIds = new Set(messages.map(({ id }) => id));
    initializedMessages = true;
  });

  $effect(() => {
    if (pinsOpen && chatScope) void loadPins(chatScope, revision);
  });

  $effect(() => () => clearTimeout(searchTimer));

  $effect(() => {
    if (!showingHistory || !history || history.revision === revision) return;
    void refreshHistory(history, revision);
  });

  async function scrollMessages() {
    await tick();
    await timelineView?.latest();
  }

  function setPinsOpen(open: boolean) {
    pinsFor = open ? chatScope : null;
    pinRequest++;
    pinPage = null;
    pinError = "";
    jumpingTo = null;
  }

  async function loadPins(scope: ChatScope, requestedRevision: number, before?: PinCursor) {
    const request = ++pinRequest;
    const current = () => pinsFor === scope && chatScope === scope && revision === requestedRevision && request === pinRequest;
    loadingPins = true;
    pinError = "";
    try {
      const page = await channelPins(scope.origin, scope.connectionId, scope.channelId, before);
      if (current()) pinPage = before && pinPage ? { ...page, messages: [...pinPage.messages, ...page.messages] } : page;
    } catch (cause) {
      if (current()) pinError = messageFrom(cause);
    } finally {
      if (current()) loadingPins = false;
    }
  }

  function setSearchOpen(open: boolean) {
    searchFor = open ? chatScope : null;
    searchRequest++;
    clearTimeout(searchTimer);
    searchQuery = "";
    searchedQuery = "";
    searchPage = null;
    searchError = "";
    searching = false;
    jumpingTo = null;
  }

  /** The server's trigram index needs at least three characters. */
  const searchable = (query: string) => Array.from(query.trim()).length >= 3;

  function queueSearch() {
    clearTimeout(searchTimer);
    searchRequest++;
    searchError = "";
    if (!searchable(searchQuery)) {
      searchPage = null;
      searchedQuery = "";
      searching = false;
      return;
    }
    searching = true;
    searchTimer = setTimeout(() => { if (chatScope) void runSearch(chatScope, searchQuery.trim()); }, 250);
  }

  async function runSearch(scope: ChatScope, query: string, before?: SearchCursor) {
    clearTimeout(searchTimer);
    const request = ++searchRequest;
    const current = () => searchFor === scope && chatScope === scope && request === searchRequest;
    searching = true;
    searchError = "";
    try {
      const page = await channelSearch(scope.origin, scope.connectionId, scope.channelId, query, before);
      if (!current()) return;
      searchPage = before && searchPage ? { ...page, messages: [...searchPage.messages, ...page.messages] } : page;
      searchedQuery = query;
    } catch (cause) {
      if (current()) searchError = messageFrom(cause);
    } finally {
      if (current()) searching = false;
    }
  }

  async function jumpToMessage(messageId: string, source: "pins" | "search" | "reply" = "pins") {
    const scope = chatScope;
    const sourceOpen = () => source === "pins" ? pinsOpen : source === "search" ? searchOpen : true;
    const showError = (message: string) => {
      if (source === "pins") pinError = message;
      else if (source === "search") searchError = message;
      else workspace.actionError = message;
    };
    if (!scope || !sourceOpen() || jumpingTo) return;
    jumpingTo = messageId;
    showError("");
    try {
      if (messages.some((entry) => entry.id === messageId)) {
        history = null;
      } else if (!displayedMessages.some((entry) => entry.id === messageId)) {
        const requestedRevision = revision;
        const entries = await channelMessageContext(scope.origin, scope.connectionId, scope.channelId, messageId);
        if (chatScope !== scope || !sourceOpen() || jumpingTo !== messageId) return;
        history = { scope, messageId, messages: entries, revision: requestedRevision };
      }
      if (source === "pins") setPinsOpen(false);
      else if (source === "search") setSearchOpen(false);
      highlight = { scope, messageId };
      await tick();
      await timelineView?.reveal(messageId);
      const target = document.getElementById(`chat-message-${messageId}`);
      if (chatScope === scope && target && messageList?.contains(target)) {
        target.tabIndex = -1;
        target.scrollIntoView({ block: "center" });
        target.focus({ preventScroll: true });
      }
    } catch (cause) {
      if (chatScope === scope && sourceOpen()) showError(messageFrom(cause));
    } finally {
      if (jumpingTo === messageId) jumpingTo = null;
    }
  }

  async function refreshHistory(current: NonNullable<typeof history>, requestedRevision: number) {
    const { scope, messageId } = current;
    try {
      const entries = await channelMessageContext(scope.origin, scope.connectionId, scope.channelId, messageId);
      if (history === current && chatScope === scope && revision === requestedRevision) {
        history = { ...current, messages: entries, revision: requestedRevision };
      }
    } catch (cause) {
      if (history === current && chatScope === scope && revision === requestedRevision) {
        workspace.actionError = messageFrom(cause);
        returnToLatest();
      }
    }
  }

  /** Opens a replied-to message, scrolling to it when it is loaded or fetching its context otherwise. */
  async function openReply(messageId: string) {
    if (displayedMessages.some(({ id }) => id === messageId)) {
      highlight = chatScope && { scope: chatScope, messageId };
      await timelineView?.reveal(messageId);
      document.getElementById(`chat-message-${messageId}`)?.scrollIntoView({ block: "center" });
      return;
    }
    await jumpToMessage(messageId, "reply");
  }

  function returnToLatest() {
    history = null;
    highlight = null;
    void scrollMessages();
  }

  async function leaveChannel() {
    await run("leave", "leave_channel");
  }

  function toggleInlineCall() {
    const next = !showingCall;
    if (workspace.callPopoutOpen) workspace.toggleCallPopout();
    inlineCall = next;
  }

  async function changeMessage(action: string, command: string, args: Record<string, unknown>) {
    workspace.actionError = "";
    if (!(await workspace.run(action, command, args))) throw new Error(workspace.actionError || $_("chat.view.requestFailed"));
  }

  function mentionLabel(kind: MentionKind, target: string) {
    if (kind === "role") return { label: roleName(snapshot?.roles, target, $_("roles.unknown")), me: myRoles.includes(target) };
    const label = target === me?.id ? me.displayName : snapshot?.presence.find((person) => person.accountId === target)?.displayName;
    return { label, me: target === me?.id };
  }

  /** The hover card for a mention pill: the person's held roles when they are known here, or the role itself. */
  function mentionCard(kind: MentionKind, target: string): MentionCardData {
    const { label, me: mine } = mentionLabel(kind, target);
    const unknown = $_("roles.unknown");
    if (kind === "role") return { kind, name: label ?? unknown, me: mine };
    const member = mine ? me : sender(target).member ?? snapshot?.presence.find(({ accountId }) => accountId === target);
    const name = label ?? member?.displayName ?? messages.findLast(({ senderId }) => senderId === target)?.senderName ?? unknown;
    return {
      kind, accountId: target, name, me: mine, badge: member?.badge,
      roles: member && heldRoles(member).map((id) => roleName(snapshot?.roles, id, unknown)),
      online: mine || Boolean(snapshot?.presence.some(({ accountId }) => accountId === target)),
    };
  }

  function focusComposer() {
    void tick().then(() => document.querySelector<HTMLElement>(".chat-pane .composer .tiptap, .chat-pane .composer input")?.focus());
  }

  function startEdit(entry: Message) {
    if (!entry.channelId) return;
    replying = null;
    editingMessage = { channelId: entry.channelId, id: entry.id, text: entry.text, html: entry.html ?? undefined, attachment: Boolean(entry.attachments?.length) };
  }

  async function saveEdit(messageId: string, text: string, html?: string, mentions?: MessageMentions) {
    workspace.actionError = "";
    return Boolean(await workspace.run("message-edit", "edit_message", { messageId, text, html, mentions }));
  }

  function startReply(entry: Message) {
    if (!entry.channelId) return;
    editingMessage = null;
    replying = { channelId: entry.channelId, id: entry.id, name: authorName(entry),
      text: entry.text.slice(0, 120) || entry.attachments?.[0]?.name || "" };
    focusComposer();
  }

  /** The sender's live connection and its channel, for their member menu. Offline senders have neither. */
  function sender(accountId: string) {
    const disabled = view.phase !== "online" || Boolean(workspace.pending);
    if (!snapshot) return { disabled };
    const rosters = { ...snapshot.channelMembers, ...(snapshot.channelId ? { [snapshot.channelId]: snapshot.members } : {}) };
    for (const [channelId, members] of Object.entries(rosters)) {
      const member = members.find((person) => person.accountId === accountId);
      if (member) return { member, channel: snapshot.channels.find(({ id }) => id === channelId), disabled };
    }
    return { disabled };
  }

  function authorName({ senderId, senderName }: Pick<Message, "senderId" | "senderName">) {
    if (senderId === me?.id) return me.displayName;
    return snapshot?.presence.find((person) => person.accountId === senderId)?.displayName
      ?? snapshot?.members.find((person) => person.accountId === senderId)?.displayName ?? senderName ?? $_("screen.share.member");
  }
</script>

<header class="workspace-header chat-header">
  <div class="heading-icon">{#if showingCall}<LayoutGrid size={19} />{:else}<MessageCircle size={19} />{/if}</div>
  <div class="flex-content">
    <div class="breadcrumb chat-breadcrumb">{$_(showingCall ? "call.view.label" : "settings.appearance.sampleChannelChat")}</div>
    <h2 class="truncate">{currentChannel?.name ?? $_("chat.view.chats")}</h2>
    {#if currentChannel?.description?.trim()}
      <Tooltip text={currentChannel.description} side="bottom">{#snippet child({ props })}
        <p {...props} class="channel-description">{currentChannel.description}</p>
      {/snippet}</Tooltip>
    {/if}
  </div>
  {#if !showingCall && chatScope && supportsSearch}
    <Popover.Root bind:open={() => searchOpen, setSearchOpen}>
      <Tooltip text={$_("chat.view.search")}>{#snippet child({ props })}
        <Popover.Trigger {...props} aria-label={$_("chat.view.search")} aria-pressed={searchOpen}
          class={[buttonVariants({ variant: "outline", size: "icon" }), "icon-button"]}>
          <Search size={18} aria-hidden="true" />
        </Popover.Trigger>
      {/snippet}</Tooltip>
      <Popover.Content side="bottom" align="end" class="pins-popover" aria-label={$_("chat.view.search")}>
        {@render searchResults()}
      </Popover.Content>
    </Popover.Root>
  {/if}
  {#if !showingCall && chatScope && supportsPins}
    <Popover.Root bind:open={() => pinsOpen, setPinsOpen}>
      <Tooltip text={$_("chat.view.pinned")}>{#snippet child({ props })}
        <Popover.Trigger {...props} aria-label={$_("chat.view.pinned")} aria-pressed={pinsOpen}
          class={[buttonVariants({ variant: "outline", size: "icon" }), "icon-button"]}>
          <Pin size={18} aria-hidden="true" />
        </Popover.Trigger>
      {/snippet}</Tooltip>
      <Popover.Content side="bottom" align="end" class="pins-popover" aria-label={$_("chat.view.pinned")}>
        {@render pinnedMessages()}
      </Popover.Content>
    </Popover.Root>
  {/if}
  {#if currentChannel?.canEdit}
    <IconButton label={$_("channelPane.edit")} disabled={!online || Boolean(pending)} onclick={() => onedit(currentChannel)}><Pencil size={19} aria-hidden="true" /></IconButton>
  {/if}
  {#if joinedCallKey}
    <IconButton label={$_(showingCall ? "call.view.showChat" : "call.view.showCall")} onclick={toggleInlineCall}>
      {#if showingCall}<MessageCircle size={18} aria-hidden="true" />{:else}<LayoutGrid size={18} aria-hidden="true" />{/if}
    </IconButton>
  {/if}
  {#if currentChannel && !showingCall}
    {@const label = isInRoom ? (voiceAvailable ? $_("voice.leave") : $_("chat.view.leaveChannel"))
      : voiceAvailable ? $_("channel.joinVoice") : $_("home.joinChannel")}
    <!-- Phones show only the icon, so the label stays as the accessible name. -->
    <Button variant="outline" class="room-toggle" aria-label={label} onclick={() => isInRoom ? leaveChannel() : onjoin(currentChannel)} disabled={!online || Boolean(pending)}>
      {#if isInRoom}<PhoneOff size={16} aria-hidden="true" />{:else}<Headphones size={16} aria-hidden="true" />{/if}
      <span class="room-toggle-label">{label}</span>
    </Button>
  {/if}
</header>

<div class="workspace chat-workspace">
  {#if online && snapshot?.motd}
    <details class="server-motd" hidden={showingCall} open>
      <summary>
        <Megaphone class="motd-icon" size={15} aria-hidden="true" />
        <span class="motd-label">{$_("server.motd.label")}</span>
        <ChevronRight class="motd-chevron" size={16} aria-hidden="true" />
      </summary>
      <div class="motd-body"><RichMessage text={snapshot.motd} html={snapshot.motdHtml} /></div>
    </details>
  {/if}
  {#if actionError || view.error || view.voiceError}
    <div class="notice" role="status"><CircleAlert size={17} /><span>{actionError || view.error || view.voiceError}</span></div>
  {/if}
  <div class="contents" bind:this={workspace.cameraViewerTarget}></div>
  <div class="contents" bind:this={workspace.screenShareViewerTarget}></div>
  {#if showingCall}
    <CallView {origin} {view} onleave={leaveChannel} controls={isDesktop} bind:shareTarget={workspace.callShareViewerTarget}
      bind:mediaControlsTarget={workspace.callMediaControlsTarget} />
    <div class="contents" bind:this={workspace.voiceToolbarTarget}></div>
  {/if}
  <FileDropZone class="chat-pane" hidden={showingCall} aria-label={$_("settings.appearance.sampleChannelChat")}
    label={$_("chat.view.dropFiles", { name: currentChannel?.name ?? "" })}
    accepts={() => composer?.acceptsFiles() ?? false} ondropfiles={(files) => composer?.dropFiles(files)}>
    {#if showingHistory}
      <div class="flex items-center justify-between gap-2 border-b border-border px-3 py-2 text-sm">
        <span>{$_("chat.view.earlier")}</span>
        <Button variant="outline" size="sm" onclick={returnToLatest}>{$_("chat.view.latest")}</Button>
      </div>
    {/if}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (Scrollable history needs a keyboard entry point.) -->
    <div class="chat-log" data-timeline tabindex="0" bind:this={messageList} role="log" aria-label={$_("chat.view.messages")}>
      {#if canRead && !showingHistory && connectionId && channelId}
        {@const scope = { origin, connectionId, channelId }}
        {#key `${scope.origin}/${scope.connectionId}/${scope.channelId}`}
          <OlderMessages viewport={messageList} available={view.channelHistory?.[scope.channelId] === true}
            load={() => loadOlderChannelMessages(scope.origin, scope.connectionId, scope.channelId)} />
        {/key}
      {/if}
      {#if canRead && displayedMessages.length}
        {#key `${origin}/${connectionId}/${channelId}/${showingHistory}`}
          <VirtualTimeline bind:this={timelineView} viewport={messageList} items={displayedMessages} keyFor={(entry) => entry.id}>
            {#snippet row(entry, index)}
              {@const own = entry.senderId === me?.id}
              {@const reply = entry.replyTo}
              <ChatMessage message={entry} messageId={entry.id} pinned={Boolean(entry.pinnedAt)}
                highlighted={highlight !== null && highlight.scope === chatScope && highlight.messageId === entry.id}
                mentioned={mentionsMe(entry, me?.id, myRoles)}
                replyTo={reply} replyName={reply && "senderId" in reply ? authorName(reply) : undefined}
                onopenreply={reply && "senderId" in reply && (chatScope || messages.some(({ id }) => id === reply.id))
                  ? () => void openReply(reply.id) : undefined}
                reactions={entry.reactions}
                onreact={canReact ? (emoji, reacted) => {
                  void run("message-react", "react_message", { channelId: entry.channelId, messageId: entry.id, emoji, reacted });
                } : undefined}
                onreply={canChat ? () => startReply(entry) : undefined}
                sender={sender(entry.senderId)} speechText={entry.stickerId ? undefined : entry.text}
                onmention={canChat ? () => void composer?.insertMention({ kind: "account", target: entry.senderId, label: authorName(entry) }) : undefined}
                previous={displayedMessages[index - 1]} name={authorName(entry)}
                editing={editDraft?.id === entry.id}
                onedit={own && canChat && !entry.stickerId ? () => startEdit(entry) : undefined}
                onpin={currentChannel?.canPinMessages && !pending ? () => {
                  void run("message-pin", "pin_message", { channelId: entry.channelId, messageId: entry.id, pinned: !entry.pinnedAt });
                } : undefined}
                ondelete={own || currentChannel?.canDeleteMessages
                  ? () => changeMessage("message-delete", "delete_message", { messageId: entry.id }) : undefined}>
                {#if entry.stickerId}
                  <StickerMessage stickerId={entry.stickerId} />
                {:else}
                  <RichMessage text={entry.text} html={entry.html} edited={entry.editedAt} mention={mentionLabel}
                    onpickmention={canChat ? (picked) => void composer?.insertMention(picked) : undefined} />
                {/if}
                <MessageMedia text={entry.text} html={entry.html} origin={workspace.serverOrigin}
                  attachments={entry.attachments?.length && snapshot ? {
                    source: channelAttachments(workspace.serverOrigin, snapshot.connectionId, entry.id),
                    names: entry.attachments.map(({ name }) => name),
                    disabled: !canChat || Boolean(pending),
                    ondownload: (file) => workspace.runAction("attachment-download", () => downloadAttachment(file)),
                  } : undefined} />
              </ChatMessage>
            {/snippet}
          </VirtualTimeline>
        {/key}
      {:else}
        <div class="chat-empty">
          <MessageCircle size={23} strokeWidth={1.5} />
          {#if view.phase === "offline" && !workspace.serverOrigin}
            <div><strong>{$_("chat.view.noServer")}</strong><p>{$_("chat.view.noServerHint")}</p></div>
            <Button variant="outline" onclick={() => workspace.showConnect()}>{$_("connect.title")}</Button>
          {:else}
            <div><strong>{canRead ? $_("chat.view.empty") : $_("chat.view.appearHere")}</strong><p>{canRead ? $_("chat.view.emptyHint") : unavailableHint}</p></div>
          {/if}
        </div>
      {/if}
    </div>
    {#if currentChannel && canRead}<TypingIndicator target={{ channelId: currentChannel.id }} />{/if}
    {#if !showingCall}<div class="contents" bind:this={workspace.voiceToolbarTarget}></div>{/if}
    {#key (snapshot?.connectionId ?? "") + "/" + (currentChannel?.id ?? "")}
      <ChatComposer bind:this={composer} channelId={currentChannel?.id ?? ""} channelName={currentChannel?.name ?? ""} enabled={canChat}
        disabledHint={outsideChat ? $_("chat.view.cannotSend") : undefined}
        replyTo={replyDraft} oncancelreply={() => { replying = null; }}
        editing={editDraft} oncanceledit={() => { editingMessage = null; }}
        onsaveedit={(text, html, mentions) => editDraft ? saveEdit(editDraft.id, text, html, mentions) : Promise.resolve(false)}
        ontyping={pingTyping} />
    {/key}
  </FileDropZone>
  <MentionCard resolve={mentionCard} />
</div>

{#snippet searchResults()}
  <header class="pins-header">
    <Search size={18} aria-hidden="true" />
    <Input class="search-input" type="search" placeholder={currentChannel ? $_("chat.view.searchNamed", { name: currentChannel.name }) : $_("chat.view.searchThis")} aria-label={$_("chat.view.search")}
      maxlength={100} spellcheck={false} autocomplete="off" bind:value={searchQuery} oninput={queueSearch}
      onkeydown={(event) => { if (event.key === "Enter" && chatScope && searchable(searchQuery)) void runSearch(chatScope, searchQuery.trim()); }} />
  </header>
  <div class="pins-list">
    {#if searchError}<p class="form-error px-1" role="alert">{searchError}</p>{/if}
    {#if searchPage?.messages.length}
      <ul class="grid gap-2" aria-label={$_("chat.view.results")}>
        {#each searchPage.messages as result (result.id)}
          {@const name = authorName(result)}
          <li class="pin-card">
            <Avatar {name} accountId={result.senderId} />
            <div class="min-w-0">
              <div class="pin-meta">
                <strong class="wrap-anywhere">{name}</strong>
                <Tooltip text={new Date(result.createdAt).toLocaleString($locale, $timeOptions)}>{#snippet child({ props })}
                  <time {...props} datetime={new Date(result.createdAt).toISOString()}>
                    {new Date(result.createdAt).toLocaleDateString($locale)}, {$messageTime.format(result.createdAt)}
                  </time>
                {/snippet}</Tooltip>
              </div>
              <p class="pin-body search-body">
                {#each matchParts(result.text, searchedQuery) as part, index (index)}
                  {#if part.match}<mark>{part.text}</mark>{:else}{part.text}{/if}
                {/each}
              </p>
              {#if result.attachmentName}
                <p class="pin-attachment"><Paperclip size={14} aria-hidden="true" /><span class="truncate">{result.attachmentName}</span></p>
              {/if}
            </div>
            <div class="pin-actions">
              <Button size="sm" variant="secondary" disabled={jumpingTo !== null} onclick={() => jumpToMessage(result.id, "search")}>
                {jumpingTo === result.id ? $_("chat.view.opening") : $_("chat.view.jump")}
              </Button>
            </div>
          </li>
        {/each}
      </ul>
    {:else if searching}
      <p class="pins-empty" role="status">{$_("chat.view.searching")}</p>
    {:else if searchPage}
      <div class="pins-empty" role="status">
        <Search size={32} strokeWidth={1.5} aria-hidden="true" />
        <p>{$_("chat.view.noMatches", { query: searchedQuery })}</p>
      </div>
    {:else}
      <p class="pins-empty">{searchQuery.trim() ? $_("chat.view.searchTooShort") : $_("chat.view.searchHint")}</p>
    {/if}
    {#if searchPage?.next && chatScope}
      <Button size="sm" variant="ghost" class="mt-2 w-full" disabled={searching} onclick={() => {
        if (chatScope && searchPage?.next) void runSearch(chatScope, searchedQuery, searchPage.next);
      }}>{searching ? $_("chat.view.loading") : $_("chat.view.searchOlder")}</Button>
    {/if}
  </div>
{/snippet}

{#snippet pinnedMessages()}
  <header class="pins-header">
    <Pin size={18} aria-hidden="true" />
    <h3>{$_("chat.view.pinnedTitle")}</h3>
  </header>
  <div class="pins-list">
    {#if pinError}<p class="form-error px-1" role="alert">{pinError}</p>{/if}
    {#if pinPage?.messages.length}
      <ul class="grid gap-2">
        {#each pinPage.messages as pin (pin.id)}
          {@const name = authorName(pin)}
          <li class="pin-card">
            <Avatar {name} accountId={pin.senderId} />
            <div class="min-w-0">
              <div class="pin-meta">
                <strong class="wrap-anywhere">{name}</strong>
                <Tooltip text={new Date(pin.createdAt).toLocaleString($locale, $timeOptions)}>{#snippet child({ props })}
                  <time {...props} datetime={new Date(pin.createdAt).toISOString()}>
                    {new Date(pin.createdAt).toLocaleDateString($locale)}, {$messageTime.format(pin.createdAt)}
                  </time>
                {/snippet}</Tooltip>
              </div>
              {#if pin.text}<div class="pin-body"><RichMessage text={pin.text} /></div>{/if}
              {#if pin.attachmentName}
                <p class="pin-attachment"><Paperclip size={14} aria-hidden="true" /><span class="truncate">{pin.attachmentName}</span></p>
              {/if}
            </div>
            <div class="pin-actions">
              <Button size="sm" variant="secondary" disabled={jumpingTo !== null} onclick={() => jumpToMessage(pin.id)}>
                {jumpingTo === pin.id ? $_("chat.view.opening") : $_("chat.view.jump")}
              </Button>
              {#if currentChannel?.canPinMessages}
                <Tooltip text={$_("chat.message.unpin")}>{#snippet child({ props })}
                  <Button {...props} size="icon-sm" variant="secondary" aria-label={$_("chat.message.unpin")} disabled={Boolean(pending)}
                    onclick={() => run("message-pin", "pin_message", { channelId: currentChannel.id, messageId: pin.id, pinned: false })}>
                    <X size={14} aria-hidden="true" />
                  </Button>
                {/snippet}</Tooltip>
              {/if}
            </div>
          </li>
        {/each}
      </ul>
      {#if pinPage.next && chatScope}
        <Button size="sm" variant="ghost" class="mt-2 w-full" disabled={loadingPins} onclick={() => {
          if (chatScope && pinPage?.next) void loadPins(chatScope, revision, pinPage.next);
        }}>{loadingPins ? $_("chat.view.loading") : $_("chat.view.morePins")}</Button>
      {/if}
    {:else if loadingPins}
      <p class="pins-empty" role="status">{$_("chat.view.loadingPins")}</p>
    {:else if pinPage}
      <div class="pins-empty">
        <Pin size={32} strokeWidth={1.5} aria-hidden="true" />
        <p>{$_("chat.view.noPins")}</p>
      </div>
    {/if}
  </div>
{/snippet}

<style>
  /* Phones keep the channel name on one line beside the header buttons. */
  @media (max-width: 760px) {
    .chat-header { gap: 6px; }
    .chat-breadcrumb, .room-toggle-label { display: none; }
    .chat-header :global(.room-toggle) { width: var(--control-height); padding: 0; }
  }
  .channel-description {
    margin: 0;
    overflow: hidden;
    color: var(--muted-foreground);
    font-size: var(--type-caption);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .server-motd {
    margin: .5rem .5rem 0;
    border: 1px solid var(--border);
    border-inline-start: 3px solid var(--primary);
    border-radius: var(--radius-md);
    background: var(--card);
  }
  .server-motd summary {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: .55rem .75rem;
    list-style: none;
    color: var(--muted-foreground);
    font-size: var(--type-small);
    font-weight: 600;
    cursor: pointer;
    user-select: none;
  }
  .server-motd summary::-webkit-details-marker { display: none; }
  .server-motd :global(.motd-icon) { flex: none; color: var(--primary); }
  .server-motd .motd-label { flex: 1; min-width: 0; }
  .server-motd :global(.motd-chevron) { flex: none; transition: transform 120ms; }
  .server-motd[open] :global(.motd-chevron) { transform: rotate(90deg); }
  .motd-body {
    margin: 0;
    padding: .5rem .75rem .75rem;
    border-top: 1px solid var(--border);
    max-height: 9rem;
    overflow: auto;
    overflow-wrap: anywhere;
  }
  .motd-body :global(p) { margin: 0; white-space: pre-wrap; }
  :global(.pins-popover) {
    width: min(26rem, calc(100vw - 1rem));
    max-height: min(70vh, 36rem);
    gap: 0;
    padding: 0;
    overflow: hidden;
  }
  .pins-header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 16px;
    border-bottom: 1px solid var(--border);
  }
  .pins-header :global(.search-input) { flex: 1; min-width: 0; }
  .search-body { margin: 0; white-space: pre-wrap; }
  .search-body mark { border-radius: 2px; background: color-mix(in srgb, var(--primary) 30%, transparent); color: inherit; }
  .pins-header h3 { margin: 0; font-size: 1rem; font-weight: 600; }
  .pins-list { min-height: 0; overflow: auto; padding: 8px; }
  .pin-card {
    position: relative;
    display: grid;
    grid-template-columns: 2rem minmax(0, 1fr);
    gap: 10px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--card);
  }
  .pin-card:hover, .pin-card:focus-within { background: var(--control-hover); }
  .pin-meta { display: flex; flex-wrap: wrap; align-items: baseline; gap: 0 8px; }
  .pin-meta time { color: var(--muted-foreground); font-size: var(--type-small); }
  .pin-body { font-size: var(--type-body, .875rem); overflow-wrap: anywhere; }
  .pin-body :global(p) { margin: 0; white-space: pre-wrap; }
  .pin-attachment { display: flex; align-items: center; gap: 4px; margin: 2px 0 0; color: var(--muted-foreground); font-size: var(--type-small); }
  .pin-actions {
    position: absolute;
    top: 6px;
    right: 6px;
    display: flex;
    gap: 4px;
    opacity: 0;
    transition: opacity 100ms;
  }
  .pin-card:hover .pin-actions, .pin-card:focus-within .pin-actions { opacity: 1; }
  @media (hover: none) { .pin-actions { opacity: 1; } }
  .pins-empty {
    display: grid;
    justify-items: center;
    gap: 8px;
    padding: 24px 16px;
    color: var(--muted-foreground);
    text-align: center;
  }
  .pins-empty p { margin: 0; }
</style>
