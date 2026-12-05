<script lang="ts">
  import { playUiSound } from "#lib/ui-sounds";
  import { Button } from "#lib/components/ui/button/index.js";
  import * as Tooltip from "#lib/components/ui/tooltip/index.js";
  import TooltipHost from "#lib/components/TooltipHost.svelte";
  import "../app.css";

  import { goto } from "$app/navigation";
  import { resolve } from "$app/paths";
  import { page } from "$app/state";
  import { AudioLines, ListTree, Server, Settings2 } from "@lucide/svelte";
  import { onDestroy, onMount, untrack } from "svelte";
  import { AudioSettings, setAudioSettings } from "#lib/media/audio.svelte";
  import { ShortcutSettings, setShortcutSettings } from "#lib/media/shortcut-settings.svelte";
  import { voiceShortcutActions, type VoicePresence } from "#lib/media/voice-shortcuts";
  import { DesktopVoice, type DesktopMediaEvent } from "#lib/media/desktop-voice";
  import PaneDivider from "#lib/components/PaneDivider.svelte";
  import { defaultMemberVolume, forgetPassword, getLocalBookmarkPasswords, getMemberVolumes, getSavedPassword, preferences, saveMemberVolumes, savePassword, type SavedServer } from "#lib/preferences";
  import AccountSetup from "#lib/components/AccountSetup.svelte";
  import LocalIdentitySetup from "#lib/components/LocalIdentitySetup.svelte";
  import DeviceLinkImport from "#lib/components/DeviceLinkImport.svelte";
  import { createHostedDeviceLink, createLocalDeviceLink } from "#lib/identity/device-link";
  import IconButton from "#lib/components/IconButton.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import UpdatePrompt from "#lib/components/UpdatePrompt.svelte";
  import WindowTitleBar from "#lib/components/WindowTitleBar.svelte";
  import ConnectServerModal from "#lib/components/server/ConnectServerModal.svelte";
  import ConnectionInfo from "#lib/components/server/ConnectionInfo.svelte";
  import ScreenSharing from "#lib/components/media/ScreenSharing.svelte";
  import CapturePicker from "#lib/components/media/CapturePicker.svelte";
  import VoiceToolbar from "#lib/components/media/VoiceToolbar.svelte";
  import CallPictureInPicture from "#lib/components/media/CallPictureInPicture.svelte";
  import { callPip } from "#lib/media/call-pip";
  import ServerRail from "#lib/components/server/ServerRail.svelte";
  import {
    apiFor, call, directRequest, messageFrom, desktopApp, offline, requestError, sendTyping, shortHost, startSession, watchDesktopSession,
    type DesktopStateSnapshot, type DesktopStateUpdate, type DirectMessage, type DirectMessageChange, type Snapshot, type DirectMessageReference, type Member, type MemberRequest, type ServerInfo, type VoiceState,
  } from "#lib/connection/client";
  import { framelessDesktopWindow, mobileApp, setNativeTitleBar, voiceApp, watchDesktop } from "#lib/connection/platform";
  import { authenticateIdentity, getIdentity, identityError, setIdentity } from "#lib/identity/identity";
  import { acknowledgeContactUnblock, archiveChange, archivedText, archiveMessages, backfillContactRoutes, backfillRetainedContacts, forgetIdentityArchive,
    forgetServerArchive, reconcileContactBlock, updateContactPreferences, watchContactRoutes } from "#lib/chat/direct-archive";
  import { contactRouteKey, contactSession, directContacts, peerOnline, routeBlocked, type ContactRoute, type ContactSession, type DirectContact } from "#lib/chat/contact-routes";
  import { ContactVerification } from "#lib/chat/contact-verification";
  import { HostedAccount, type AccountPreferences, type BookmarkPassword } from "#lib/identity/hosted-account";
  import { identityModeKey, readLocalIdentity, rememberIdentityMode, type LocalProfile } from "#lib/identity/local-identity";
  import { createProfilePictureCache } from "#lib/identity/profile-picture";
  import { createCustomEmojiImageCache } from "#lib/chat/custom-emojis";
  import { browserServerOrigin, browserSessions } from "#lib/connection/browser-session";
  import { certificateApproval, inspectServer, trustServer, type CertificateContact } from "#lib/connection/server-trust";
  import { applyAppearance, readAppearance, saveAppearance, systemPrefersDark, type Appearance } from "#lib/theme";
  import { readChatDisplay, saveChatDisplay, setChatDisplay, type ChatDisplay } from "#lib/chat/chat-display";
  import { mobilePaneSwipe } from "#lib/mobile-pane-swipe";
  import { setWorkspace, type ChannelPlacement, type MobilePane, type RoomView } from "#lib/workspace";
  import PokeBanner from "#lib/components/pokes/PokeBanner.svelte";
  import PokeDialog from "#lib/components/pokes/PokeDialog.svelte";
  import { forgetAllPokes, forgetServerPokes } from "#lib/pokes/poke-log";
  import { PokeCenter, pokeAvailability, setPokes, type IncomingPoke, type PokeTarget } from "#lib/pokes/pokes.svelte";
  import { NotificationCenter, setNotifications } from "#lib/notifications/notifications.svelte";
  import { warmUpSpeech } from "#lib/speech/speech.svelte";
  import { _, t } from "#lib/i18n";
  import { ActivityController, setActivities } from "#lib/activities/state.svelte";
  import { gameAudio } from "#lib/activities/audio/unlock";

  let { children } = $props();
  const desktopVoice = new DesktopVoice(updateDesktopVoice);
  const audio = setAudioSettings(new AudioSettings(desktopVoice));
  const shortcuts = setShortcutSettings(new ShortcutSettings(audio));
  const voiceAvailable = voiceApp();
  let chatDisplay = $state.raw(readChatDisplay());
  setChatDisplay({
    get value() { return chatDisplay; },
    update(value: ChatDisplay) {
      chatDisplay = value;
      return saveChatDisplay(value);
    },
  });

  type Target = { origin: string; info: ServerInfo };
  const deviceName = desktopApp() ? "Korero.chat Desktop" : mobileApp() ? "Korero.chat Mobile" : "Korero.chat Web";

  let viewport = $state(1200);
  const mobileVoice = $derived(mobileApp() || viewport <= 760);
  let savedRailWidth = $state(230);
  let savedChannelWidth = $state(366);
  let railMax = $derived(Math.max(180, Math.min(340, viewport - 530)));
  let railWidth = $derived(Math.min(savedRailWidth, railMax));
  let channelMax = $derived(Math.max(222, Math.min(500, viewport - railWidth - 298)));
  let channelWidth = $derived(Math.min(savedChannelWidth, channelMax));

  function resizePane(pane: "rail" | "channel", value: number, commit: boolean) {
    if (pane === "rail") savedRailWidth = value;
    else savedChannelWidth = value;
    if (commit) void preferences.local.put({ key: pane, value }).catch((error) => { actionError = messageFrom(error); });
  }

  /** A signed-in server. The client stays connected to every saved server at once. */
  interface ServerConnection {
    origin: string;
    info: ServerInfo | null;
    view: VoiceState;
    unread: ReadonlyMap<string, number>;
    memberVolumes: Record<string, number>;
    /** Why automatic sign-in stopped. Selecting the server runs the interactive connect flow. */
    attention: string;
  }
  const focusKey = "focusedServer";
  let connections = $state.raw<ReadonlyMap<string, ServerConnection>>(new Map());
  // The server shown in the workspace. Other connections keep running in the background.
  let serverOrigin = $state("");
  const focused = $derived(connections.get(serverOrigin));
  const view = $derived(focused?.view ?? offline);
  // Prefer a voice session on the focused server, otherwise keep showing the one we are joined to.
  const voiceConnection = $derived(focused?.view.phase === "online" && focused.view.snapshot?.channelId
    ? focused
    : [...connections.values()].find((entry) => entry.view.phase === "online" && entry.view.snapshot?.channelId));
  const voiceSnapshot = $derived(voiceConnection?.view.snapshot);
  const ownVoiceMember = $derived(voiceSnapshot?.members.find(({ connectionId }) => connectionId === voiceSnapshot?.connectionId));
  // A screen share belongs to the voice server, so it stays running while another server is
  // being viewed and renders inline only when the voice server itself is focused.
  const viewingVoice = $derived(Boolean(voiceConnection) && focused?.origin === voiceConnection?.origin);
  // Android shrinks the app into a picture-in-picture window while in a voice channel.
  let pictureInPicture = $state(false);
  const serverInfo = $derived(focused?.info ?? null);
  const memberVolumes = $derived(focused?.memberVolumes ?? {});
  let resolveRestored = () => {};
  // Desktop sessions survive a renderer reload. Wait for them before connecting saved servers.
  const restored = new Promise<void>((resolve) => { resolveRestored = resolve; });
  let savedServers = $state.raw<SavedServer[]>([]);
  let serverOrder = $state.raw<string[]>();
  let serverOrderUpdate = Promise.resolve(false);
  let bookmarkPasswords: BookmarkPassword[] = [];
  let hostedAccount = $state.raw<HostedAccount>();
  let deviceAppearance = readAppearance();
  let appearance = $state.raw(deviceAppearance);
  let appearanceRestored = $state(false);
  let username = $state("");
  let identityReady = $derived(Boolean(username));
  let setup = $state<"hosted" | "local" | "link" | "transfer" | null>(null);
  let profileUpdate = Promise.resolve();
  let connectOpen = $state(false);
  let connectBusy = $state(false);
  let connectError = $state("");
  let bookmarkOrigin = $state("");
  let discoverAddress = $state(import.meta.env.VITE_DEFAULT_SERVER || "");
  let trustPrompt = $state<(CertificateContact & { previous?: string }) | null>(null);
  let discovery = $state.raw<Target | null>(null);
  let accessPrompt = $state(false);
  let invitationRequired = $state(false);
  let setupToken = $state("");
  let serverCode = $state("");
  let serverPassword = $state("");
  let savedServerPassword = $state<string>();
  let removingServer = $state.raw<SavedServer | null>(null);
  let removeServerOpen = $state(false);
  let removing = $state(false);
  let removeError = $state("");
  let remembered = $state(true);
  let pending = $state("");
  let memberVolumeUpdate = Promise.resolve(true);
  let actionError = $state("");
  let selectedChannelId = $state<string | null>(null);
  let mobilePane = $state<MobilePane>(typeof window !== "undefined" && mobileApp() ? "servers" : "room");
  const swipePanes = mobilePaneSwipe(() => onWorkspace ? mobilePane : "settings", (pane) => {
    if (pane === "settings") void goto(resolve("/settings"));
    else openWorkspace(pane);
  });
  let roomView = $state<RoomView>("chat");
  let screenShareViewerTarget = $state<HTMLElement>();
  let screenShareControlsTarget = $state<HTMLElement>();
  let contactKey = $state<string | null>(null);
  let contactFocus = $state<{ id: string; createdAt: number; origin: string } | null>(null);
  /** A member opened for a direct message before any message was exchanged, so no contact route is stored yet. */
  let pendingPeer = $state.raw<{ origin: string; accountId: string; name: string } | null>(null);
  let indexedContacts = $state.raw<ContactRoute[]>([]);
  let proofRevision = $state(0);
  const verification = new ContactVerification(() => { proofRevision++; });
  const contactIdentity = $derived(username ? getIdentity()?.publicKey : undefined);
  const contactSessions = $derived([...connections.values()].flatMap((entry) => {
    const { snapshot, phase } = entry.view;
    return phase === "online" && snapshot?.directMessages && entry.info
      ? [{ origin: entry.origin, serverId: entry.info.serverId, snapshot, unread: entry.unread, typing: entry.view.typing }] : [];
  }));
  const contactRoutes = $derived(indexedContacts.filter(({ identity }) => identity === contactIdentity));
  const allContacts = $derived(directContacts(contactRoutes, contactSessions, contactProofCurrent));
  const contacts = $derived(allContacts.filter(({ closed }) => !closed));
  // A server-local contact keeps its route key as the contact key until a proof links it, so look it up by route too.
  const activeContact = $derived(contactKey ? allContacts.find(({ key }) => key === contactKey)
    ?? allContacts.find(({ routes }) => routes.some(({ key }) => key === contactKey))
    ?? (pendingPeer ? contactFor(pendingPeer.origin, pendingPeer.accountId, pendingPeer.name) : undefined) : undefined);

  $effect(() => {
    if (!contactIdentity) return;
    const subscription = watchContactRoutes(contactIdentity).subscribe({
      next: (routes) => { indexedContacts = routes; },
      error: () => { indexedContacts = []; },
    });
    return () => subscription.unsubscribe();
  });

  $effect(() => {
    verification.sync(contactIdentity ? getIdentity() : undefined, contactSessions, contactRoutes);
  });

  const pendingBlocks = new Map<string, boolean>();
  $effect(() => { syncContactBlocks(contactRoutes, contactSessions); });

  function syncContactBlocks(routes: readonly ContactRoute[], sessions: readonly ContactSession[]) {
    for (const route of routes) {
      const session = contactSession(route, sessions);
      const blockedAccounts = session?.snapshot.directMessages?.blockedAccounts;
      if (!session || !blockedAccounts || route.blocked === undefined) continue;
      const { connectionId } = session.snapshot;
      const key = JSON.stringify([route.key, connectionId]);
      if (pendingBlocks.has(key)) continue;
      const blocked = route.blocked;
      const serverBlocked = blockedAccounts.includes(route.peerId);
      if (blocked && (route.blockConfirmed || serverBlocked)) {
        if (Boolean(route.blockConfirmed) !== serverBlocked) void reconcileContactBlock(route, serverBlocked).catch(() => {});
        continue;
      }
      const request = directRequest(connectionId, "direct.block", { accountId: route.peerId, blocked });
      pendingBlocks.set(key, blocked);
      void request.then(() => {
        if (!blocked) return acknowledgeContactUnblock(route);
      }).catch((cause) => {
        if (connections.get(route.origin)?.view.snapshot?.connectionId === connectionId) actionError = messageFrom(cause);
      }).finally(() => {
        pendingBlocks.delete(key);
        const current = contactRoutes.find((candidate) => candidate.key === route.key);
        if (current?.blocked !== undefined && current.blocked !== blocked) syncContactBlocks([current], contactSessions);
      });
    }
  }

  const backfilledContactSessions = new Map<string, string>();
  onDestroy(() => verification.stop());

  function contactProofCurrent(route: ContactRoute, session: ContactSession) {
    // Read the revision so both the sidebar and the delivery route update after a valid proof.
    void proofRevision;
    return verification.isCurrent(route, session);
  }
  const directChangeListeners = new Set<(origin: string, connectionId: string, change: DirectMessageChange) => void>();
  let connectionInfo = $state.raw<{ origin: string; viewerId: string; connectionId: string } | null>(null);
  const notifications = setNotifications(new NotificationCenter(desktopApp()));
  const pokes = setPokes(new PokeCenter(notifications, {
    request: (viewerId, accountId, message) => directRequest(viewerId, "direct.poke", { accountId, message }),
    activate: replyToPoke,
    serverName,
  }));
  onDestroy(() => pokes.dispose());
  let pokeTarget = $state.raw<(PokeTarget & { maxLength: number }) | null>(null);

  let me = $derived(view.snapshot?.account);
  let online = $derived(view.phase === "online");
  const profilePictureCache = createProfilePictureCache();
  const customEmojiImages = createCustomEmojiImageCache(async (id, origin) => {
    const { data, error } = await apiFor(origin!).emojis.get(id);
    if (error || !data) throw requestError(error);
    return data;
  });
  const customEmojis = $derived(view.snapshot?.customEmojis ?? []);
  const avatarIds = $derived(new Map(view.snapshot?.presence.map(({ accountId, avatarId }) => [accountId, avatarId])));
  let serverPermissions = $derived(view.snapshot?.serverPermissions ?? []);
  let canAdminister = $derived(online && Boolean(serverInfo?.serverAdministration) &&
    (["manageRoles", "manageSettings", "manageInvitations", "manageEmojis"].some((permission) => serverPermissions.includes(permission)) ||
      Boolean(serverInfo?.extendedServerAdministration && serverPermissions.includes("viewAdmin"))));
  let onWorkspace = $derived(page.route.id === "/");
  // Saved servers, plus connections the user chose not to save.
  const railServers = $derived.by(() => {
    const entries = [
      ...[...connections.keys()].filter((origin) => !savedServers.some((entry) => entry.origin === origin))
        .map((origin) => ({ origin, name: serverName(origin) })),
      ...savedServers.map((entry) => ({ ...entry, name: connections.get(entry.origin)?.info?.name ?? entry.name })),
    ];
    if (serverOrder?.length) {
      const positions = new Map(serverOrder.map((origin, index) => [origin, index]));
      const end = serverOrder.length;
      entries.sort((a, b) => (positions.get(a.origin) ?? end) - (positions.get(b.origin) ?? end));
    }
    return entries.map((entry) => {
      const connection = connections.get(entry.origin);
      return {
        origin: entry.origin,
        name: entry.name,
        connected: Boolean(connection),
        attention: connection?.attention,
        phase: connection?.view.phase,
        connecting: connectBusy && bookmarkOrigin === entry.origin && !connectOpen,
        focused: entry.origin === serverOrigin,
        actions: serverActions(entry),
      };
    });
  });
  // Keep saved bookmark names in step with a server that has been renamed.
  $effect(() => {
    const renamed = savedServers.flatMap((entry) => {
      const name = connections.get(entry.origin)?.info?.name;
      return name && name !== entry.name ? [{ ...entry, name }] : [];
    });
    if (!renamed.length) return;
    void updateSavedServers((servers) => servers.map((entry) => {
      const renamedEntry = renamed.find(({ origin }) => origin === entry.origin);
      return renamedEntry ? { ...entry, name: renamedEntry.name } : entry;
    })).catch(() => {});
  });
  let serverTitle = $derived(serverInfo?.name ?? (serverOrigin ? shortHost(serverOrigin) : online ? $_("app.connectedServer") : $_("app.noServer")));
  let bannerImageUrl = $derived(view.snapshot?.bannerImageUrl === undefined ? serverInfo?.bannerImageUrl ?? null : view.snapshot.bannerImageUrl);
  let claimOwnership = $derived(Boolean(discovery?.info.setupRequired && setupToken.trim()));
  let needsPassword = $derived(Boolean(discovery?.info.passwordRequired && !savedServerPassword &&
    (claimOwnership || !discovery.info.invitationPasswordBypass || !serverCode.trim())));
  let status = $derived($_(`app.status.${
    view.phase === "online" || view.phase === "connecting" || view.phase === "reconnecting" || view.phase === "error" ? view.phase : "offline"}`));

  setWorkspace({
    get identity() {
      const identity = getIdentity();
      if (username && identity) return { provider: hostedAccount?.origin, username, publicKey: identity.publicKey };
    },
    showAccountSetup() { if (identityReady && !connectBusy && !pending && !removing) setup = "transfer"; },
    async createDeviceLink() {
      if (hostedAccount) return createHostedDeviceLink(hostedAccount);
      const profile = await readLocalIdentity();
      if (!profile) throw new Error(t("app.noIdentityToLink"));
      return createLocalDeviceLink(profile);
    },
    async createAccountRecoveryCode() {
      if (!hostedAccount) throw new Error(t("errors.recoveryUnsupported"));
      return hostedAccount.createRecoveryCode();
    },
    signOut,
    get appearance() { return appearance; },
    updateAppearance,
    get view() { return view; },
    get activeVoice() {
      return voiceConnection ? { origin: voiceConnection.origin, view: voiceConnection.view } : undefined;
    },
    get serverOrigin() { return serverOrigin; },
    get serverId() { return serverInfo?.serverId ?? ""; },
    get serverTitle() { return serverTitle; },
    get bannerImageUrl() { return bannerImageUrl; },
    get canAdminister() { return canAdminister; },
    get serverSettings() { return roomView === "serverSettings" && canAdminister ? serverSettings : undefined; },
    get channelBackgrounds() { return Boolean(serverInfo?.channelBackgrounds); },
    get channelIcons() { return Boolean(serverInfo?.channelIcons); },
    get talkPower() { return serverInfo?.talkPower === true; },
    get profilePictures() { return serverInfo?.profilePictures === true; },
    avatarId(accountId) { return accountId === me?.id ? me.avatarId : avatarIds.get(accountId); },
    profilePicture: profilePictureCache.get,
    cacheProfilePicture: profilePictureCache.set,
    get customEmojis() { return customEmojis; },
    get customEmojiLimits() { return serverInfo?.customEmojiLimits; },
    customEmojiImage(id, origin = serverOrigin) { return customEmojiImages.get(id, origin); },
    customEmojisFor(origin) { return connections.get(origin)?.view.snapshot?.customEmojis ?? []; },
    attachmentLimitFor(origin) {
      const entry = connections.get(origin);
      return entry?.view.snapshot?.maxAttachmentBytes ?? entry?.info?.maxAttachmentBytes ?? 0;
    },
    serverName,
    get maxAttachmentBytes() { return view.snapshot?.maxAttachmentBytes ?? serverInfo?.maxAttachmentBytes ?? 0; },
    get richChat() { return serverInfo?.richChat === true; },
    get maxWebSocketBytes() { return serverInfo?.maxWebSocketBytes; },
    get screenSharing() { return Boolean(serverInfo?.screenSharing); },
    get screenShareViewerTarget() { return screenShareViewerTarget; },
    set screenShareViewerTarget(value) { screenShareViewerTarget = value; },
    get screenShareControlsTarget() { return screenShareControlsTarget; },
    set screenShareControlsTarget(value) { screenShareControlsTarget = value; },
    get channelAudioQuality() { return Boolean(serverInfo?.channelAudioQuality); },
    get mobileVoice() { return mobileVoice; },
    get channelWidth() { return channelWidth; },
    get channelMax() { return channelMax; },
    resizeChannel(value, commit) { resizePane("channel", value, commit); },
    get pending() { return pending; },
    get actionError() { return actionError; },
    set actionError(value) { actionError = value; },
    get selectedChannelId() { return selectedChannelId; },
    set selectedChannelId(value) { selectedChannelId = value; },
    viewChannel(connectionId, channelId) {
      const origin = serverOrigin;
      if (!origin) return;
      const request = desktopApp() ? call("view_channel", { origin, connectionId, channelId })
        : browserSessions.session(origin).viewChannel(connectionId, channelId);
      void request.catch(() => {});
    },
    sendTyping(target, origin = serverOrigin) {
      const entry = connections.get(origin);
      const connectionId = entry?.view.snapshot?.connectionId;
      if (entry?.view.phase !== "online" || !connectionId || entry.info?.typingIndicators !== true || !chatDisplay.sendTypingIndicators) return;
      void sendTyping(origin, connectionId, target).catch(() => {});
    },
    get mobilePane() { return mobilePane; },
    set mobilePane(value) { mobilePane = value; },
    get roomView() { return roomView; },
    set roomView(value) { roomView = value; },
    get contacts() { return contacts; },
    get allContacts() { return allContacts; },
    get contact() { return activeContact; },
    get contactSessions() { return contactSessions; },
    get contactFocus() { return contactFocus; },
    get contactViewKey() { return `${contactKey}/${contactFocus?.id ?? ""}`; },
    contactProofCurrent,
    showContact,
    showDirectMessage,
    closeContact,
    hideDirectContact,
    blockDirectContact,
    watchDirectChanges,
    showPoke,
    poke: quickPoke,
    showConnectionInfo,
    showConnect,
    showServerSettings,
    run,
    canSetVoicePresence,
    setVoicePresence,
    runAction,
    memberAction,
    requestTalk,
    memberVolume(accountId) { return memberVolumes[accountId] ?? defaultMemberVolume; },
    setMemberVolume,
    reorderChannel,
    disconnect,
  });

  const activities = setActivities(new ActivityController({
    voice: () => voiceConnection ? { origin: voiceConnection.origin, view: voiceConnection.view } : undefined,
    focusedOrigin: () => serverOrigin,
    supported: (origin) => connections.get(origin)?.info?.activities === true,
    roomView: () => roomView,
    showActivity() {
      const origin = voiceConnection?.origin;
      if (origin && origin !== serverOrigin) focusServer(origin);
      roomView = "activity";
      openWorkspace("room");
    },
    showChat,
  }));

  // Leaving or losing the activity returns the content pane to chat; the voice call is untouched.
  $effect(() => {
    if (roomView === "activity" && !activities.visible) roomView = "chat";
  });

  // Opening an activity from the channel tree joins its voice channel first, then shows it.
  $effect(() => {
    const pending = activities.pendingChannel;
    if (!pending || activities.scope?.channel.id !== pending) return;
    activities.pendingChannel = null;
    activities.open();
  });

  // A short chime when the turn comes round while the game is hidden behind chat. It respects the game volume.
  let lastTurn: { id: string; revision: number; mine: boolean } | undefined;
  let lastLobbyPlayers: Set<string> | undefined;
  let lastActivity: { id: string; channelId: string } | null = null;
  $effect(() => {
    const detail = activities.detail;
    const mine = activities.myTurn;
    const previous = lastTurn;
    lastTurn = detail ? { id: detail.id, revision: detail.revision, mine } : undefined;
    if (detail && mine && !activities.visible && previous?.id === detail.id && !previous.mine && detail.revision > previous.revision) {
      gameAudio.notify("turn");
    }
    // Cue when someone joins or leaves the activity lobby you are in.
    if (!detail || detail.phase !== "lobby") {
      lastLobbyPlayers = undefined;
      return;
    }
    const ids = new Set(detail.players.map(({ accountId }) => accountId));
    const previousPlayers = lastLobbyPlayers;
    lastLobbyPlayers = ids;
    if (!previousPlayers) return;
    const selfId = activities.scope?.snapshot.account.id;
    if ([...ids].some((id) => !previousPlayers.has(id) && id !== selfId)) playUiSound("memberJoined");
    if ([...previousPlayers].some((id) => !ids.has(id) && id !== selfId)) playUiSound("memberLeft");
  });

  // Play a sound when an activity in this voice channel closes.
  $effect(() => {
    const detail = activities.detail;
    const summary = activities.channelActivity;
    const current = detail ? { id: detail.id, channelId: detail.channelId }
      : summary ? { id: summary.id, channelId: summary.channelId } : null;
    const previous = lastActivity;
    lastActivity = current;
    if (previous && !current && previous.channelId === (activities.scope?.channel.id ?? previous.channelId)) {
      playUiSound("activityEnd");
    }
  });

  // Swap between the light and dark picks when the device's colour scheme changes.
  let systemDark: boolean | undefined;
  $effect(() => {
    const dark = systemPrefersDark();
    if (systemDark !== undefined && systemDark !== dark) untrack(() => { if (appearance.followSystem) applyAppearance(appearance); });
    systemDark = dark;
  });

  // Keep the desktop window's frame in step with the appearance preference.
  $effect(() => {
    if (desktopApp()) void setNativeTitleBar(appearance.nativeTitleBar === true, appearanceRestored).catch(() => {});
  });

  onMount(() => {
    applyAppearance(appearance);
    void audio.load();
    void shortcuts.load();
    void restoreIdentityMode();
    warmUpSpeech();
    void preferences.local.bulkGet(["rail", "channel", "server-order"])
      .then(([rail, channel, order]) => {
        if (typeof rail?.value === "number") savedRailWidth = Math.max(180, Math.min(340, rail.value));
        if (typeof channel?.value === "number") savedChannelWidth = Math.max(222, Math.min(500, channel.value));
        if (Array.isArray(order?.value)) serverOrder ??= order.value.filter((origin): origin is string => typeof origin === "string");
      }).catch((error) => { actionError = messageFrom(error); });
    if (!desktopApp()) {
      resolveRestored();
      const stop = browserSessions.watch(applyView);
      return () => { stop(); shortcuts.dispose(); audio.dispose(); setIdentity(); };
    }
    let mounted = true;
    let unlisten: (() => void) | undefined;
    let stopMedia: (() => void) | undefined;
    void watchDesktop<DesktopMediaEvent>("korero:media", (event) => desktopVoice.event(event)).then((stop) => {
      if (mounted) stopMedia = stop;
      else stop();
    }).catch((error) => { if (mounted) actionError = messageFrom(error); });
    let receivedBeforeRestore: DesktopStateUpdate[] | undefined = [];
    let desktopRevision = 0;
    function receiveDesktopUpdate({ origin, changes, revision }: DesktopStateUpdate) {
      if (revision <= desktopRevision) return;
      desktopRevision = revision;
      const previous = connections.get(origin)?.view;
      if (!previous) return;
      applyView(origin, { ...previous, directChange: undefined, contactProof: undefined, activityClosed: undefined, ...changes });
    }
    watchDesktopSession((state) => {
      if (!mounted) return;
      if (receivedBeforeRestore) receivedBeforeRestore.push(state);
      else receiveDesktopUpdate(state);
    }).then(async (stop) => {
      if (!mounted) return stop();
      unlisten = stop;
      const { revision, sessions } = await call<DesktopStateSnapshot>("voice_state", { withRevision: true });
      if (!mounted) return;
      desktopRevision = revision;
      for (const state of sessions) {
        if (connections.has(state.origin)) continue;
        setConnection(state.origin, {});
        applyView(state.origin, { ...offline, ...state }, false);
        serverOrigin ||= state.origin;
        void getServerInfo(state.origin).then(async (info) => {
          setConnection(state.origin, { info }, false);
          const memberVolumes = await getMemberVolumes(info.serverId).catch(() => ({}));
          if (connections.has(state.origin)) desktopVoice.setVolumes(state.origin, memberVolumes);
          setConnection(state.origin, { memberVolumes }, false);
        }).catch(() => {});
      }
      for (const state of receivedBeforeRestore ?? []) receiveDesktopUpdate(state);
      receivedBeforeRestore = undefined;
      await audio.load();
    }).catch((error: unknown) => {
      receivedBeforeRestore = undefined;
      if (mounted) actionError = messageFrom(error);
    }).finally(resolveRestored);
    return () => {
      mounted = false;
      unlisten?.();
      stopMedia?.();
      shortcuts.dispose();
      audio.dispose();
      setIdentity();
    };
  });

  async function restoreIdentityMode() {
    try {
      const hosted = await HostedAccount.restore();
      if (hosted) {
        useHostedIdentity(hosted, false);
        const { account, data } = hosted;
        const legacy = data.serverPasswords === undefined ? await getLocalBookmarkPasswords(data.servers).catch(() => []) : [];
        try {
          await updateAccount(account, (current) => {
            if (!legacy.length || current.serverPasswords !== undefined) return current;
            const origins = new Set(current.servers.map(({ origin }) => origin));
            return { ...current, serverPasswords: legacy.filter(({ origin }) => origins.has(origin)) };
          });
        } catch {
          if (hostedAccount === account && data.serverPasswords === undefined) bookmarkPasswords = legacy;
        }
        if (hostedAccount === account) void connectSaved();
        return;
      }
      if (localStorage.getItem(identityModeKey) === "local") {
        const profile = await readLocalIdentity();
        if (profile) return useLocalIdentity(profile);
      }
    } catch (error) { actionError = messageFrom(error); }
    finally { appearanceRestored = true; }
    setup = "hosted";
  }

  function useLocalIdentity(profile: LocalProfile) {
    setIdentity(profile.identity);
    username = profile.username;
    savedServers = profile.servers;
    setup = null;
    rememberIdentityMode("local");
    void connectSaved();
  }

  async function continueLocally() {
    const profile = await readLocalIdentity();
    if (profile) useLocalIdentity(profile);
    else setup = "local";
  }

  async function transferIdentity(provider: string, name: string, password: string) {
    await profileUpdate;
    if (hostedAccount) return hostedAccount.transfer(provider, name, password);
    const profile = await readLocalIdentity();
    if (!profile) throw new Error(t("app.localIdentityUnavailable"));
    return HostedAccount.open(provider, name, password, {
      privateKey: async () => profile.identity.privateKey,
      servers: profile.servers,
      serverPasswords: await getLocalBookmarkPasswords(profile.servers),
      appearance: deviceAppearance,
    });
  }

  function applyAccountPreferences(data: AccountPreferences) {
    savedServers = data.servers;
    bookmarkPasswords = data.serverPasswords ?? [];
    const next = data.appearance ?? deviceAppearance;
    if (JSON.stringify(appearance) !== JSON.stringify(next)) {
      appearance = next;
      applyAppearance(next);
    }
  }

  function useHostedIdentity({ account, identity, data }: Awaited<ReturnType<typeof HostedAccount.open>>, connect = true) {
    setIdentity(identity);
    username = account.username;
    hostedAccount = account;
    applyAccountPreferences(data);
    setup = null;
    rememberIdentityMode("hosted");
    if (connect) void connectSaved();
  }

  async function signOut() {
    const account = hostedAccount;
    if (!account || connectBusy || pending || removing) return false;
    if (!await runAction("disconnect", disconnectAll)) return false;
    return runAction("sign-out", async () => {
      await account.signOut();
      const identity = getIdentity();
      if (identity) await forgetIdentityArchive(identity.publicKey);
      await forgetAllPokes().catch(() => {});
      setIdentity();
      username = "";
      savedServers = [];
      bookmarkPasswords = [];
      hostedAccount = undefined;
      appearance = deviceAppearance;
      applyAppearance(appearance);
      resetConnect("");
      connectOpen = false;
      setup = "hosted";
    });
  }

  function queueProfileUpdate(work: () => Promise<void>) {
    const next = profileUpdate.then(work);
    profileUpdate = next.catch(() => {});
    return next;
  }

  function updateAccount(account: HostedAccount, edit: (data: AccountPreferences) => AccountPreferences) {
    return queueProfileUpdate(async () => {
      if (hostedAccount !== account) return;
      const data = await account.updatePreferences(edit);
      if (hostedAccount === account) applyAccountPreferences(data);
    });
  }

  function refreshHostedAccount() {
    const account = hostedAccount;
    if (account) void updateAccount(account, (data) => data).catch(() => {});
  }

  async function updateAppearance(edit: (appearance: Appearance) => Appearance) {
    const account = hostedAccount;
    if (account) {
      await updateAccount(account, (data) => ({ ...data, appearance: edit(data.appearance ?? deviceAppearance) }));
      return true;
    }
    deviceAppearance = edit(deviceAppearance);
    appearance = deviceAppearance;
    return saveAppearance(appearance);
  }

  function updateSavedServers(edit: (servers: SavedServer[]) => SavedServer[], password?: BookmarkPassword) {
    const account = hostedAccount;
    if (account) return updateAccount(account, (data) => {
      const servers = edit(data.servers);
      const origins = new Set(servers.map(({ origin }) => origin));
      const serverPasswords = data.serverPasswords?.filter(({ origin }) => origins.has(origin) && origin !== password?.origin);
      if (password) return { ...data, servers, serverPasswords: [...serverPasswords ?? [], password] };
      return { ...data, servers, serverPasswords };
    });
    return queueProfileUpdate(async () => {
      if (hostedAccount) return;
      const servers = await preferences.transaction("rw", preferences.servers, async () => {
        const previous = await preferences.servers.toArray();
        const entries = edit(previous);
        const origins = new Set(entries.map(({ origin }) => origin));
        await preferences.servers.bulkDelete(previous.filter(({ origin }) => !origins.has(origin)).map(({ origin }) => origin));
        await preferences.servers.bulkPut(entries);
        return entries;
      });
      if (!hostedAccount) savedServers = servers;
    });
  }

  /** Adds or updates a connection. `create` is false for late updates that must not revive a removed server. */
  function setConnection(origin: string, patch: Partial<ServerConnection>, create = true) {
    const current = connections.get(origin);
    if (!current && !create) return;
    const next = new Map(connections);
    next.set(origin, { origin, info: null, view: offline, unread: new Map(), memberVolumes: {}, attention: "", ...current, ...patch });
    connections = next;
  }

  function removeConnection(origin: string) {
    if (!connections.has(origin)) return;
    desktopVoice.leave(origin);
    const next = new Map(connections);
    next.delete(origin);
    connections = next;
    backfilledContactSessions.delete(origin);
  }

  function serverName(origin: string) {
    return connections.get(origin)?.info?.name ?? savedServers.find((entry) => entry.origin === origin)?.name ?? shortHost(origin);
  }

  function applyView(origin: string | undefined, state: VoiceState, notify = true) {
    // The desktop service reports a crash without an origin. It affects every server.
    if (!origin) {
      for (const key of connections.keys()) applyView(key, state, notify);
      return;
    }
    const entry = connections.get(origin);
    if (!entry) return;
    const previous = entry.view;
    const channel = state.snapshot?.channelId;
    if (state.activityClosed && state.snapshot && previous.activity) {
      activities.showClosedResult(origin, state.snapshot.connectionId, previous.activity, state.activityClosed);
    }
    if (origin === serverOrigin && channel && channel !== previous.snapshot?.channelId) selectedChannelId = channel;
    if (notify) {
      announceOwnChanges(previous, state);
      announceRoomChanges(previous.snapshot, state.snapshot);
    }
    if (notify && state.lastPoke && state.lastPoke.id !== previous.lastPoke?.id && !blocksPeer(origin, state.snapshot, state.lastPoke.senderId)) {
      pokes.receive(origin, state.lastPoke, entry.info?.serverId ?? "");
    }
    if (notify && state.lastMention && state.lastMention.messageId !== previous.lastMention?.messageId) {
      notifyMention(origin, state.lastMention, state.snapshot);
    }
    const archiving = archiveDirectMessages(entry, previous, state);
    const roomChanged = previous.snapshot?.channelId !== channel || previous.snapshot?.connectionId !== state.snapshot?.connectionId;
    const view = desktopApp() ? { ...state, ...desktopVoice.update(origin, state, entry.memberVolumes, roomChanged) } : state;
    setConnection(origin, { view }, false);
    const snapshot = state.snapshot;
    if (archiving && snapshot) void archiving.then((result) => {
      if (result) recordDirectArrivals(origin, entry.info?.serverId, snapshot, result.accepted, notify);
    });
    if (state.snapshot && state.phase === "online" && entry.info && contactIdentity) {
      const snapshot = state.snapshot;
      if (backfilledContactSessions.get(origin) !== snapshot.connectionId) {
        backfilledContactSessions.set(origin, snapshot.connectionId);
        const identity = contactIdentity;
        const scope = { origin, serverId: entry.info.serverId, ownerId: snapshot.account.id, connectionId: snapshot.connectionId };
        const isCurrent = () => connections.get(origin)?.view.snapshot?.connectionId === scope.connectionId;
        void backfillContactRoutes(scope, identity).then(() => {
          if (isCurrent() && snapshot.directMessages?.persistent) return backfillRetainedContacts(scope, identity, isCurrent,
            (listener) => watchDirectChanges(origin, scope.connectionId, listener));
        }).catch(() => {});
      }
      if (state.contactProof) verification.receive({ origin, serverId: entry.info.serverId, snapshot, unread: entry.unread }, state.contactProof);
    }
    if (state.directChange && state.snapshot) {
      for (const receive of directChangeListeners) receive(origin, state.snapshot.connectionId, state.directChange);
    }
    updateTalkContext();
  }

  function blocksPeer(origin: string, snapshot: Snapshot | null, peerId: string) {
    if (!snapshot) return false;
    const serverId = connections.get(origin)?.info?.serverId;
    return snapshot.directMessages?.blockedAccounts?.includes(peerId) || contactRoutes.some((route) =>
      route.origin === origin && route.serverId === serverId && route.ownerId === snapshot.account.id && route.peerId === peerId && route.blocked === true);
  }

  function recordDirectArrivals(origin: string, serverId: string | undefined, snapshot: Snapshot, messages: readonly DirectMessage[], notify: boolean) {
    const current = connections.get(origin);
    if (!current || current.view.snapshot?.connectionId !== snapshot.connectionId) return;
    const incoming = messages.filter(({ recipientId, senderId }) => recipientId === snapshot.account.id && !blocksPeer(origin, current.view.snapshot, senderId));
    if (!incoming.length) return;
    if (notify) notifyDirectMessages(origin, serverId, incoming, snapshot);
    const unread = new Map(current.unread);
    const viewingRoom = onWorkspace && (mobilePane === "room" || viewport > 760);
    for (const { senderId } of incoming) {
      if (viewingRoom && roomView === "contact" && activeContact?.routes.some((route) => route.origin === origin && route.serverId === serverId &&
        route.ownerId === snapshot.account.id && route.peerId === senderId)) continue;
      unread.set(senderId, (unread.get(senderId) ?? 0) + 1);
    }
    setConnection(origin, { unread }, false);
  }

  /** Stores new direct messages and their edits and deletes in this device's archive, so they stay readable and searchable. */
  function archiveDirectMessages(entry: ServerConnection, previous: VoiceState, state: VoiceState) {
    const serverId = entry.info?.serverId;
    const snapshot = state.snapshot;
    if (!serverId || !snapshot || (previous.directMessages === state.directMessages && !state.directChange)) return;
    const scope = { origin: entry.origin, serverId, ownerId: snapshot.account.id, connectionId: snapshot.connectionId };
    const key = ({ id, senderId, recipientId }: DirectMessageReference) => `${senderId}/${recipientId}/${id}`;
    const seen = new Set(previous.directMessages?.map(key));
    const arrived = state.directMessages?.filter((message) => !seen.has(key(message)) && !blocksPeer(entry.origin, snapshot,
      message.senderId === scope.ownerId ? message.recipientId : message.senderId)) ?? [];
    const archiving = arrived.length ? archiveMessages(scope, arrived, { live: true }).catch(() => {}) : undefined;
    if (state.directChange) void archiveChange(scope, state.directChange).catch(() => {});
    return archiving;
  }

  function watchDirectChanges(origin: string, connectionId: string, listener: (change: DirectMessageChange) => void) {
    const receive = (sourceOrigin: string, sourceConnection: string, change: DirectMessageChange) => {
      if (sourceOrigin === origin && sourceConnection === connectionId) listener(change);
    };
    directChangeListeners.add(receive);
    return () => directChangeListeners.delete(receive);
  }

  function notifyMention(origin: string, mention: NonNullable<VoiceState["lastMention"]>, snapshot: Snapshot | null | undefined) {
    const channel = snapshot?.channels.find(({ id }) => id === mention.channelId);
    notifications.alert("mentions", {
      sound: "mention",
      title: t("app.mentionedYou", { name: mention.senderName }),
      body: channel ? t("app.mentionLocation", { channel: channel.name, server: serverName(origin) }) : serverName(origin),
      preview: mention.text,
      tag: `mention:${origin}/${mention.channelId}`,
      onclick: () => openChannelChat(origin, mention.channelId),
    });
  }

  /** Alerts once per sender, so a burst of messages from one person is a single notification. */
  function notifyDirectMessages(origin: string, serverId: string | undefined, incoming: readonly DirectMessage[], snapshot: Snapshot) {
    const latest = new Map(incoming.map((message) => [message.senderId, message]));
    for (const message of latest.values()) {
      const name = message.senderName ?? snapshot?.presence.find(({ accountId }) => accountId === message.senderId)?.displayName ?? t("app.someone");
      notifications.alert("directMessages", {
        sound: "directMessage",
        title: t("app.newDirectMessage", { name }),
        body: serverName(origin),
        // Direct messages are end-to-end encrypted, so the text exists only once this device decrypts it.
        preview: serverId && notifications.preferences.previews
          ? archivedText(serverId, message) : undefined,
        tag: `direct:${origin}/${message.senderId}`,
        onclick: () => {
          showDirectMessage({ accountId: message.senderId, displayName: name }, origin);
        },
      });
    }
  }

  function openChannelChat(origin: string, channelId: string) {
    if (connections.get(origin)?.view.phase !== "online") return;
    focusServer(origin);
    selectedChannelId = channelId;
    showChat();
  }

  /**
   * Cues joining, switching and leaving channels and losing the server from the snapshot, so a
   * move, kick or ban by an admin sounds the same as doing it yourself. Leaving another server's
   * channel to join one here stays silent.
   */
  function announceOwnChanges(before: VoiceState, after: VoiceState) {
    if (before.phase === "online" && after.phase !== "online") {
      playUiSound("disconnect");
      return;
    }
    // The desktop app reconnects by itself after a drop; a manual connect plays its cue in `finishConnection`.
    if (before.phase === "reconnecting" && after.phase === "online") {
      playUiSound("connect");
      return;
    }
    const was = before.snapshot;
    const now = after.snapshot;
    if (!was || !now || was.connectionId !== now.connectionId || was.channelId === now.channelId) return;
    if (now.channelId) playUiSound("channel");
    else if (pending !== "join") playUiSound("disconnect");
  }

  /**
   * Cues screen shares, viewers joining your stream, cameras and members joining or leaving.
   * Shares that were already live on joining stay silent, as do changes while switching channels.
   */
  function announceRoomChanges(before: VoiceState["snapshot"], after: VoiceState["snapshot"]) {
    if (!before || !after || before.channelId !== after.channelId || before.connectionId !== after.connectionId) return;
    const producers = (snapshot: VoiceState["snapshot"], source: "screens" | "cameras") =>
      new Set((snapshot?.[source] ?? []).map(({ producerId }) => producerId));
    const was = { screens: producers(before, "screens"), cameras: producers(before, "cameras") };
    const now = { screens: producers(after, "screens"), cameras: producers(after, "cameras") };
    const appeared = (source: "screens" | "cameras") => [...now[source]].some((id) => !was[source].has(id));
    const disappeared = (source: "screens" | "cameras") => [...was[source]].some((id) => !now[source].has(id));
    if (appeared("screens")) playUiSound("screenShareStart");
    else if (appeared("cameras")) playUiSound("cameraStart");
    if (disappeared("screens")) playUiSound("screenShareStop");
    else if (disappeared("cameras")) playUiSound("cameraStop");
    // Viewer lists exist only on your own shares. A share that just started or stopped counts as neither.
    const hasNew = (list: string[] | undefined, than: string[] | undefined) => !!list && !!than && list.some((id) => !than.includes(id));
    const ownShares = (after.screens ?? []).filter(({ connectionId }) => connectionId === after.connectionId).map(({ producerId, viewerAccountIds }) =>
      ({ now: viewerAccountIds, was: before.screens?.find((share) => share.producerId === producerId)?.viewerAccountIds }));
    if (ownShares.some(({ now, was }) => hasNew(now, was))) playUiSound("screenShareViewerJoined");
    if (ownShares.some(({ now, was }) => hasNew(was, now))) playUiSound("screenShareViewerLeft");
    announceModeration(before, after);
    const others = (snapshot: NonNullable<VoiceState["snapshot"]>) =>
      new Set(snapshot.members.map(({ connectionId }) => connectionId).filter((id) => id !== after.connectionId));
    const stayed = others(before);
    const present = others(after);
    if ([...present].some((id) => !stayed.has(id))) playUiSound("memberJoined");
    if ([...stayed].some((id) => !present.has(id))) playUiSound("memberLeft");
    const canGrantTalkHere = after.channels?.find((channel) => channel.id === after.channelId)?.canGrantTalk === true;
    const newTalkRequests = (after.members ?? []).filter((member) =>
      member.connectionId !== after.connectionId && member.talkRequest &&
      !before.members?.some((previous) => previous.connectionId === member.connectionId &&
        previous.talkRequest?.requestedAt === member.talkRequest?.requestedAt));
    if (canGrantTalkHere && newTalkRequests.length) playUiSound("talkRequest");
    const previousActivities = new Set((before.activities ?? []).map(({ id }) => id));
    if ((after.activities ?? []).some(({ id, channelId }) => !previousActivities.has(id) && channelId === after.channelId)) playUiSound("activityStart");
  }

  /** The AFK state this device just asked for, so the snapshot that confirms it doesn't cue a second time. */
  let requestedAfk: boolean | undefined;

  /**
   * Cues a moderator muting, deafening or marking you AFK, and lifting a mute or deafen. Your own
   * toggles cue in `setVoicePresence`; a moderator change that leaves you as you were stays silent.
   */
  function announceModeration(before: NonNullable<VoiceState["snapshot"]>, after: NonNullable<VoiceState["snapshot"]>) {
    const self = (snapshot: NonNullable<VoiceState["snapshot"]>) => snapshot.members.find(({ connectionId }) => connectionId === after.connectionId);
    const was = self(before);
    const now = self(after);
    if (!was || !now) return;
    const deafened = (member: typeof now) => Boolean(member.deafened || member.adminDeafened);
    const muted = (member: typeof now) => Boolean(member.muted || member.adminMuted || deafened(member));
    if (was.adminDeafened !== now.adminDeafened && deafened(was) !== deafened(now)) playUiSound(deafened(now) ? "deafen" : "undeafen");
    else if (was.adminMuted !== now.adminMuted && muted(was) !== muted(now)) playUiSound(muted(now) ? "mute" : "unmute");
    if (Boolean(was.afk) !== Boolean(now.afk)) {
      if (requestedAfk === Boolean(now.afk)) requestedAfk = undefined;
      else if (now.afk) playUiSound("afk");
    }
  }

  function updateDesktopVoice(origin: string) {
    const view = connections.get(origin)?.view;
    if (!view) return;
    setConnection(origin, { view: { ...view, ...desktopVoice.status(origin) } }, false);
    updateTalkContext();
  }

  // Push-to-talk follows the server with the active voice channel, which may be in the background.
  function updateTalkContext() {
    const state = [...connections.values()].map((entry) => entry.view).find((entry) => entry.voice === "active" && entry.snapshot?.channelId);
    const channel = state?.snapshot?.channelId;
    const connection = state?.snapshot?.connectionId;
    const member = state?.snapshot?.members.find(({ connectionId }) => connectionId === connection);
    audio.setTalkContext(state?.phase === "online" && state.voice === "active" && !state.whisperChannelId && connection && channel && member &&
      !member.muted && !member.adminMuted && !member.deafened && !member.adminDeafened && !member.afk
      ? { channelId: channel, connectionId: connection } : undefined);
  }

  function focusServer(origin: string, keepContact = false) {
    if (origin !== serverOrigin) {
      if (!keepContact) {
        roomView = "chat";
        contactKey = null;
        pendingPeer = null;
      }
      pokeTarget = null;
      connectionInfo = null;
      selectedChannelId = connections.get(origin)?.view.snapshot?.channelId ?? null;
      serverOrigin = origin;
    }
    if (origin) void preferences.local.put({ key: focusKey, value: origin }).catch(() => {});
  }

  /** Connects to every saved server that allows auto-connect and is not already connected. */
  async function connectSaved() {
    await restored;
    if (!identityReady) return;
    if (!serverOrigin) {
      const preferred = await preferences.local.get(focusKey).then((entry) => entry?.value).catch(() => undefined);
      const entry = savedServers.find(({ origin }) => origin === preferred) ?? savedServers.find((saved) => saved.autoConnect !== false) ?? savedServers[0];
      if (entry && !serverOrigin) serverOrigin = entry.origin;
    }
    await Promise.all(savedServers.filter((entry) => entry.autoConnect !== false).map(({ origin }) => autoConnect(origin)));
  }

  /**
   * Signs in without prompting. A server that needs a certificate decision, password or
   * enrollment keeps an `attention` message, and selecting it runs the interactive flow.
   */
  async function autoConnect(origin: string) {
    if (connections.has(origin)) return;
    setConnection(origin, { view: { ...offline, phase: "connecting" } });
    try {
      if (certificateApproval()) {
        const contact = await inspectServer(origin);
        const previous = (await preferences.trust.get(contact.origin))?.fingerprint;
        if (contact.origin !== origin || !(previous === contact.fingerprint || (!previous && contact.publiclyTrusted))) {
          throw new Error(t("app.checkCertificate"));
        }
        if (!connections.has(origin)) return;
        await trustServer(origin, previous ?? null);
      }
      if (!desktopApp()) await browserSessions.select(origin);
      const info = await getServerInfo(origin);
      setConnection(origin, { info }, false);
      if (!info.identityAuthentication || !info.identityEnrollment || info.setupRequired) {
        throw new Error(t("app.openToFinish"));
      }
      const password = info.passwordRequired ? await getBookmarkPassword(origin, info.serverId) : undefined;
      if (!connections.has(origin)) return;
      const login = await authenticateIdentity(origin, info.serverId, deviceName, { operation: "login", password });
      if (login.status === 401 && info.passwordRequired && !password) throw new Error(t("app.enterPassword"));
      if (login.status !== 200) throw identityError(login);
      if (!connections.has(origin)) return;
      await beginSession(origin, info);
    } catch (error) {
      const message = messageFrom(error);
      setConnection(origin, { attention: message, view: { ...offline, phase: "error", error: message } }, false);
    }
  }

  async function beginSession(origin: string, info: ServerInfo) {
    await audio.load();
    const volumes = await getMemberVolumes(info.serverId).catch(() => ({}));
    setConnection(origin, { info, memberVolumes: volumes, attention: "",
      view: { ...(connections.get(origin)?.view ?? offline), phase: "connecting", error: null } });
    await startSession(origin, volumes);
  }

  function openWorkspace(pane: MobilePane) {
    mobilePane = pane;
    if (!onWorkspace) void goto(resolve("/"));
  }

  function resetConnect(address: string) {
    discoverAddress = address;
    discovery = null;
    trustPrompt = null;
    connectError = "";
    accessPrompt = false;
    invitationRequired = false;
    setupToken = "";
    serverCode = "";
    serverPassword = "";
    savedServerPassword = undefined;
    remembered = true;
    bookmarkOrigin = "";
  }

  function showConnect(address = "") {
    if (!identityReady || connectBusy || pending) return;
    resetConnect(address);
    connectOpen = true;
  }

  /** A live server becomes the focus. Otherwise this runs the interactive connect flow. */
  function selectServer(origin: string) {
    if (!identityReady || connectBusy || pending) return;
    if (isLive(origin)) {
      // A contact conversation hides the channel pane, so picking any server (even the focused one) leaves it.
      if (roomView === "contact") {
        contactKey = null;
        contactFocus = null;
        roomView = "chat";
      }
      focusServer(origin);
      openWorkspace("channels");
      return;
    }
    selectBookmark(origin);
  }

  function isLive(origin: string) {
    const entry = connections.get(origin);
    return Boolean(entry && !entry.attention && ["online", "connecting", "reconnecting"].includes(entry.view.phase));
  }

  function selectBookmark(origin: string) {
    if (!identityReady || connectBusy || pending) return;
    resetConnect(origin);
    bookmarkOrigin = origin;
    void discoverServer();
  }

  async function loadServer(contact: CertificateContact, fingerprint: string | null, rememberTrust = false) {
    const origin = await trustServer(contact.origin, fingerprint);
    if (!desktopApp()) await browserSessions.select(origin);
    if (rememberTrust) await preferences.trust.put({ origin, fingerprint: contact.fingerprint });
    await discoverServerInfo(origin);
  }

  async function discoverServerInfo(origin: string) {
    const target = { origin, info: await getServerInfo(origin) };
    discovery = target;
    if (!target.info.identityAuthentication || !target.info.identityEnrollment) {
      throw new Error(t("app.updateServer"));
    }
    if (target.info.passwordRequired) {
      savedServerPassword = await getBookmarkPassword(origin, target.info.serverId);
    }
    if (target.info.setupRequired) {
      accessPrompt = true;
      connectOpen = true;
      return;
    }
    await signIn(target);
  }

  async function getServerInfo(origin: string): Promise<ServerInfo> {
    const result = await apiFor(origin).server.info.get();
    if (result.error) throw requestError(result.error);
    if (!result.data || !("serverId" in result.data)) throw new Error(t("app.noServerDetails"));
    return result.data;
  }

  async function getBookmarkPassword(origin: string, serverId: string) {
    if (hostedAccount) return bookmarkPasswords.find((entry) => entry.origin === origin && entry.serverId === serverId)?.password;
    return getSavedPassword(origin, serverId).catch(() => undefined);
  }

  function promptServerPassword(target: Target, rejectedPassword?: string) {
    if (rejectedPassword && rejectedPassword === savedServerPassword) {
      savedServerPassword = undefined;
      const { origin, info: { serverId } } = target;
      const account = hostedAccount;
      const forget = account ? updateAccount(account, (data) => ({
        ...data,
        serverPasswords: data.serverPasswords?.filter((entry) =>
          entry.origin !== origin || entry.serverId !== serverId || entry.password !== rejectedPassword),
      })) : forgetPassword(origin, serverId, "", rejectedPassword);
      void forget.catch(() => {});
    }
    accessPrompt = true;
    connectOpen = true;
  }

  async function loginIdentity(target: Target) {
    const password = target.info.passwordRequired ? serverPassword || savedServerPassword : undefined;
    const login = await authenticateIdentity(target.origin, target.info.serverId, deviceName, { operation: "login", password });
    if (login.status === 200) await finishConnection(target, password);
    else if (login.status === 401 && target.info.passwordRequired) {
      serverCode = "";
      invitationRequired = false;
      promptServerPassword(target, password);
      if (!password) throw new Error(t("app.enterPassword"));
      throw identityError(login);
    }
    return login;
  }

  async function signIn(target: Target) {
    const login = await loginIdentity(target);
    if (login.status === 200) return;
    if (login.status !== 404) throw identityError(login);
    if (target.info.registration === "disabled") {
      throw new Error(t("app.registrationClosed"));
    }
    const needsInvitation = target.info.registration !== "open" && !serverCode.trim();
    if (needsInvitation || (needsPassword && !serverPassword)) {
      invitationRequired ||= needsInvitation;
      accessPrompt = true;
      connectOpen = true;
      return;
    }
    await enroll(target);
  }

  function discover(event: SubmitEvent) {
    event.preventDefault();
    void discoverServer();
  }

  async function discoverServer() {
    if (connectBusy) return;
    connectBusy = true;
    connectError = "";
    try {
      const [address, invitation, ...extra] = discoverAddress.trim().split("#");
      if (extra.length || (invitation !== undefined && !/^[A-Za-z0-9_-]{43}$/.test(invitation))) {
        throw new Error(t("app.fullInvitation"));
      }
      serverCode = invitation ?? "";
      if (!certificateApproval()) {
        const origin = browserServerOrigin(address);
        if (focusLive(origin)) return;
        await browserSessions.select(origin);
        await discoverServerInfo(origin);
        return;
      }
      const contact = await inspectServer(address);
      if (focusLive(contact.origin)) return;
      const previous = (await preferences.trust.get(contact.origin))?.fingerprint;
      if (previous === contact.fingerprint) await loadServer(contact, previous);
      else if (!previous && contact.publiclyTrusted) await loadServer(contact, null);
      else {
        trustPrompt = { ...contact, previous };
        connectOpen = true;
      }
    } catch (error) {
      connectError = messageFrom(error);
      connectOpen = true;
    } finally {
      connectBusy = false;
    }
  }

  // Entering the address of a server that is already connected shows it.
  function focusLive(origin: string) {
    if (!isLive(origin)) return false;
    focusServer(origin);
    connectOpen = false;
    openWorkspace("channels");
    return true;
  }

  async function approveTrust() {
    if (!trustPrompt || connectBusy) return;
    const contact = trustPrompt;
    connectBusy = true;
    connectError = "";
    trustPrompt = null;
    try {
      await loadServer(contact, contact.fingerprint, true);
    } catch (error) {
      connectError = messageFrom(error);
      connectOpen = true;
    } finally {
      connectBusy = false;
    }
  }

  async function submitServerCode(event: SubmitEvent) {
    event.preventDefault();
    if (!discovery || connectBusy) return;
    connectBusy = true;
    connectError = "";
    try {
      if (claimOwnership) await enroll(discovery);
      else await signIn(discovery);
    } catch (error) {
      connectError = messageFrom(error);
    } finally {
      connectBusy = false;
    }
  }

  async function enroll(target: Target) {
    const code = serverCode.trim();
    const bootstrap = claimOwnership;
    const password = target.info.passwordRequired && (bootstrap || !code || !target.info.invitationPasswordBypass)
      ? serverPassword || savedServerPassword : undefined;
    if (!bootstrap && target.info.registration === "disabled") {
      throw new Error(t("app.registrationClosed"));
    }
    const result = await authenticateIdentity(target.origin, target.info.serverId, deviceName,
      bootstrap
        ? { operation: "bootstrap", displayName: username, token: setupToken.trim(), password }
        : { operation: "register", displayName: username, invitation: code || undefined, password });
    if (bootstrap && result.status === 404) {
      const response = await apiFor(target.origin).server.info.get();
      if (!response.error && response.data && "serverId" in response.data && !response.data.setupRequired) {
        const updated = { ...target, info: response.data };
        setupToken = "";
        discovery = updated;
        await signIn(updated);
        return;
      }
    }
    if (!bootstrap && result.status === 409) {
      const login = await loginIdentity(target);
      if (login.status === 200) return;
    }
    if (bootstrap && result.status === 401 && target.info.passwordRequired) {
      promptServerPassword(target, password);
      throw new Error(t("app.checkSetupToken"));
    }
    if (!bootstrap && result.status === 401) {
      if (code && !needsPassword) throw new Error(t("app.invitationInvalid"));
      if (!code && target.info.passwordRequired) promptServerPassword(target, password);
    }
    if (result.status !== 201) throw identityError(result);
    const account = result.body;
    if (!account || typeof account !== "object" || !("account" in account)) {
      throw new Error(t("app.noAccount"));
    }
    if (bootstrap) {
      target = { ...target, info: { ...target.info, setupRequired: false } };
      discovery = target;
      setupToken = "";
    }
    await finishConnection(target, password);
  }

  async function finishConnection(target: Target, password?: string) {
    focusServer(target.origin);
    try {
      await beginSession(target.origin, target.info);
    } catch (error) {
      actionError = messageFrom(error);
    }
    if (connections.get(target.origin)?.view.phase === "online") playUiSound("connect");
    if (!hostedAccount && password && password !== savedServerPassword) {
      await savePassword(target.origin, target.info.serverId, password).catch(() => {
        actionError = t("app.passwordSaveError");
      });
    }
    if (remembered) {
      const previous = savedServers.find(({ origin }) => origin === target.origin);
      const entry: SavedServer = { name: target.info.name, origin: target.origin, passwordRequired: target.info.passwordRequired };
      if (previous?.autoConnect === false) entry.autoConnect = false;
      const credential = password && password !== savedServerPassword
        ? { origin: entry.origin, serverId: target.info.serverId, password }
        : undefined;
      try {
        await updateSavedServers((servers) => [entry, ...servers.filter(({ origin }) => origin !== entry.origin)], credential);
      } catch (error) { actionError = messageFrom(error); }
    }
    connectOpen = false;
    openWorkspace("channels");
    connectError = "";
    discoverAddress = target.origin;
    serverCode = "";
    setupToken = "";
    serverPassword = "";
    savedServerPassword = undefined;
  }

  async function runAction(action: string, work: () => Promise<unknown>) {
    if (pending) return false;
    pending = action;
    actionError = "";
    try {
      await work();
      return true;
    } catch (error) {
      actionError = messageFrom(error);
      return false;
    } finally {
      pending = "";
    }
  }

  /** Runs a session command on the focused server. */
  function run(action: string, command: string, args?: Record<string, unknown>) {
    return runFor(serverOrigin, action, command, args);
  }

  function canSetVoicePresence(field: VoicePresence) {
    if (!voiceAvailable || pending || !voiceSnapshot?.channels.some(({ id }) => id === voiceSnapshot.channelId) || !ownVoiceMember) return false;
    if (field === "afk") return ownVoiceMember.afk !== undefined;
    return !ownVoiceMember.afk && (field === "muted" ? !ownVoiceMember.adminMuted : !ownVoiceMember.adminDeafened);
  }

  async function setVoicePresence(field: VoicePresence, value?: boolean, afkMessage?: string) {
    if (!voiceConnection || !ownVoiceMember || !canSetVoicePresence(field)) return false;
    const current = ownVoiceMember[field];
    const next = value ?? !current;
    if (next === current && afkMessage === undefined) return true;
    const [action, sound] = field === "muted" ? ["mute", next ? "mute" : "unmute"] as const
      : field === "deafened" ? ["deafen", next ? "deafen" : "undeafen"] as const
      : ["afk", next ? "afk" : "back"] as const;
    const args = field === "afk" ? { afk: next, afkMessage: afkMessage ?? "" } : { [field]: next };
    if (field === "afk" && current !== next) requestedAfk = next;
    const success = await runFor(voiceConnection.origin, action, "set_presence", args);
    if (field === "afk" && !success) requestedAfk = undefined;
    if (success && current !== next) playUiSound(sound);
    return success;
  }

  $effect(() => callPip.watch((active) => { pictureInPicture = active; }, (action) => {
    if (action === "leave") void leaveVoice();
    else void setVoicePresence(action === "mute" ? "muted" : "deafened");
  }));

  $effect(() => {
    const member = voiceAvailable && voiceConnection ? ownVoiceMember : undefined;
    void callPip.update(member ? {
      active: true,
      muted: Boolean(member.muted || member.adminMuted || member.deafened || member.adminDeafened),
      deafened: Boolean(member.deafened || member.adminDeafened),
      canMute: canSetVoicePresence("muted"),
      canDeafen: canSetVoicePresence("deafened"),
    } : { active: false });
  });

  async function leaveVoice() {
    if (!voiceConnection) return;
    await runFor(voiceConnection.origin, "leave", "leave_channel");
  }

  // Grab shortcuts system-wide only while in a voice channel, so they don't take keys from other apps otherwise.
  $effect(() => shortcuts.syncGlobal(Boolean(voiceConnection)));

  $effect(() => shortcuts.onGlobal((id, pressed) => {
    if (id === "talk") {
      if (pressed) audio.pressTalk();
      else audio.releaseTalk();
      return;
    }
    const action = pressed && voiceShortcutActions.find((entry) => entry.id === id);
    if (action && canSetVoicePresence(action.field)) void setVoicePresence(action.field, action.value);
  }));

  function handleShortcut(event: KeyboardEvent) {
    audio.talkKeyDown(event);
    const action = shortcuts.matchVoiceAction(event);
    if (!action || !canSetVoicePresence(action.field)) return;
    event.preventDefault();
    void setVoicePresence(action.field, action.value);
  }

  /** Runs a session command on a specific server connection. */
  function runFor(origin: string, action: string, command: string, args?: Record<string, unknown>) {
    return runAction(action, () => {
      if (!origin) throw new Error(t("errors.connectFirst"));
      if (desktopApp()) return call(command, { ...args, origin });
      if (command === "join_channel") return browserSessions.joinChannel(origin, args?.channelId as string, (args?.password as string | null) ?? undefined);
      const session = browserSessions.session(origin);
      if (command === "save_channel") return session.saveChannel(args?.payload as Record<string, unknown>);
      if (command === "delete_channel") return session.deleteChannel(args?.channelId as string);
      if (command === "leave_channel") return session.leaveChannel();
      if (command === "set_presence") return session.setPresence(args);
      if (command === "send_message") return session.channel(args?.channelId as string).send({ text: args?.text as string, html: args?.html as string | undefined,
        replyTo: args?.replyTo as string | undefined, mentions: args?.mentions as { accounts?: string[]; roles?: string[] } | undefined,
        stickerId: args?.stickerId as string | undefined });
      if (command === "edit_message") return session.editMessage(args?.messageId as string, args?.text as string, args?.html as string | undefined,
        args?.mentions as { accounts?: string[]; roles?: string[] } | undefined);
      if (command === "delete_message") return session.deleteMessage(args?.messageId as string);
      if (command === "rename_emoji") return session.renameCustomEmoji(args?.id as string, args?.name as string);
      if (command === "delete_emoji") return session.deleteCustomEmoji(args?.id as string);
      if (command === "react_message") return session.reactToMessage(args?.channelId as string, args?.messageId as string,
        args?.emoji as string, args?.reacted === true);
      if (command === "pin_message") return session.setMessagePin(args?.channelId as string, args?.messageId as string, args?.pinned === true);
      throw new Error(t("app.voiceDesktopOnly"));
    });
  }

  function reorderChannel(channelId: string, targetId: string, placement: ChannelPlacement, parentId?: string | null) {
    return runAction("channel-order", async () => {
      const response = await apiFor(serverOrigin).channels.order.patch({ channelId, targetId, placement, parentId });
      if (response.error) throw requestError(response.error);
    });
  }

  function memberAction(request: MemberRequest) {
    const origin = serverOrigin;
    return runAction(request.kind, () => desktopApp() ? call("member_action", { ...request, origin })
      : browserSessions.session(origin).memberAction(request));
  }

  async function requestTalk(options?: { message?: string; cancel?: boolean }) {
    const connection = voiceConnection;
    if (!connection) return false;
    const origin = connection.origin;
    const message = options?.message?.trim();
    return runAction("requestTalk", async () => {
      if (desktopApp()) {
        await call("request_talk", { origin, cancel: options?.cancel === true, ...(message ? { message } : {}) });
      } else {
        const session = browserSessions.session(origin);
        if (options?.cancel) await session.cancelTalkRequest();
        else await session.requestTalk(message || undefined);
      }
    });
  }

  function setMemberVolume(accountId: string, level: number) {
    const origin = serverOrigin;
    const serverId = serverInfo?.serverId;
    const isCurrentServer = () => serverOrigin === origin && serverInfo?.serverId === serverId;
    memberVolumeUpdate = memberVolumeUpdate.then(async () => {
      if (!isCurrentServer() || view.phase !== "online" || pending === "disconnect") return false;
      actionError = "";
      try {
        if (!desktopApp()) browserSessions.session(origin).setMemberVolume(accountId, level);
        if (!isCurrentServer()) return false;
        const next = { ...memberVolumes };
        if (level === defaultMemberVolume) delete next[accountId];
        else next[accountId] = level;
        desktopVoice.setVolumes(origin, next);
        setConnection(origin, { memberVolumes: next }, false);
        if (serverId) await saveMemberVolumes(serverId, next);
        return true;
      } catch (error) {
        if (isCurrentServer()) actionError = messageFrom(error);
        return false;
      }
    });
    return memberVolumeUpdate;
  }

  async function disconnect(origin = serverOrigin) {
    if (connectBusy || !origin) return false;
    if (!await runAction("disconnect", () => disconnectServer(origin))) return false;
    playUiSound("disconnect");
    return true;
  }

  async function disconnectServer(origin: string) {
    removeConnection(origin);
    if (origin === serverOrigin) {
      const next = [...connections.keys()].find(isLive) ?? "";
      focusServer(next, roomView === "contact");
      openWorkspace("room");
    }
    updateTalkContext();
    if (desktopApp()) await call("disconnect", { origin });
    else await browserSessions.disconnect(origin);
  }

  async function disconnectAll() {
    await Promise.all([...connections.keys()].map(disconnectServer));
  }

  function showServerSettings() {
    if (!canAdminister || connectBusy || pending) return;
    roomView = "serverSettings";
    openWorkspace("room");
  }

  function showChat() {
    roomView = "chat";
    openWorkspace("room");
  }

  function closeContact() {
    contactKey = null;
    contactFocus = null;
    pendingPeer = null;
    roomView = "chat";
    openWorkspace("servers");
  }

  /** The contact for a member of a connected server, or a server-local one with no messages yet. */
  function contactFor(origin: string, accountId: string, name: string): DirectContact | undefined {
    const session = contactSessions.find((candidate) => candidate.origin === origin);
    if (!session || !contactIdentity || accountId === session.snapshot.account.id) return;
    const address = { identity: contactIdentity, origin: session.origin, serverId: session.serverId,
      ownerId: session.snapshot.account.id, peerId: accountId };
    const key = contactRouteKey(address);
    const known = allContacts.find(({ routes }) => routes.some((route) => route.key === key));
    if (known) return known;
    const route = contactRoutes.find((entry) => entry.key === key) ?? { ...address, key, peerName: name };
    return { key, name, routes: [route], online: peerOnline(session, accountId), unread: 0, closed: Boolean(route.closed),
      blocked: routeBlocked(route, contactSessions) };
  }

  function clearContactUnread(contact: DirectContact) {
    for (const route of contact.routes) {
      const entry = connections.get(route.origin);
      if (!entry?.unread.has(route.peerId) || !contactSession(route, contactSessions)) continue;
      const unread = new Map(entry.unread);
      unread.delete(route.peerId);
      setConnection(route.origin, { unread }, false);
    }
  }

  async function hideDirectContact(contact: DirectContact) {
    try {
      await updateContactPreferences(contact.routes, { closed: true });
      clearContactUnread(contact);
      if (roomView === "contact" && activeContact?.key === contact.key) closeContact();
    } catch (cause) { actionError = messageFrom(cause); }
  }

  async function blockDirectContact(contact: DirectContact, blocked: boolean) {
    try {
      await updateContactPreferences(contact.routes, { blocked, blockConfirmed: undefined });
      if (blocked) clearContactUnread(contact);
    } catch (cause) { actionError = messageFrom(cause); }
  }

  function showContact(contact: DirectContact, focus?: { id: string; createdAt: number; origin: string }) {
    if (pendingPeer && !contact.routes.some(({ origin, peerId }) => origin === pendingPeer?.origin && peerId === pendingPeer.accountId)) pendingPeer = null;
    contactKey = contact.key;
    contactFocus = focus ?? null;
    clearContactUnread(contact);
    roomView = "contact";
    openWorkspace("room");
  }

  function showDirectMessage({ accountId, displayName }: Pick<Member, "accountId" | "displayName">, origin = serverOrigin) {
    const contact = contactFor(origin, accountId, displayName);
    if (!contact) return;
    pendingPeer = { origin, accountId, name: displayName };
    showContact(contact);
  }

  /** Who the user can poke on `origin` right now, or undefined when the server or recipient does not allow it. */
  function pokeTargetFor(origin: string, { accountId, displayName }: Pick<Member, "accountId" | "displayName">): PokeTarget | undefined {
    const connection = connections.get(origin);
    const snapshot = connection?.view.snapshot;
    if (connection?.view.phase !== "online" || !snapshot || blocksPeer(origin, snapshot, accountId) || pokeAvailability(snapshot, accountId) !== "available") return;
    return { origin, serverId: connection.info?.serverId ?? "", ownerId: snapshot.account.id, viewerId: snapshot.connectionId, accountId, displayName };
  }

  function showPoke(member: Pick<Member, "accountId" | "displayName">, origin = serverOrigin) {
    const target = pokeTargetFor(origin, member);
    const maxLength = connections.get(origin)?.view.snapshot?.pokeMaxLength;
    if (!target || !maxLength) return;
    pokeTarget = { ...target, maxLength };
  }

  function quickPoke(member: Pick<Member, "accountId" | "displayName">) {
    const target = pokeTargetFor(serverOrigin, member);
    if (target) void pokes.quickSend(target);
  }

  function replyToPoke(poke: IncomingPoke) {
    if (connections.get(poke.origin)?.view.phase !== "online") return;
    showDirectMessage({ accountId: poke.senderId, displayName: poke.senderName }, poke.origin);
    pokes.dismiss(poke.key);
  }

  function pokeBack(poke: IncomingPoke) {
    const target = pokeTargetFor(poke.origin, { accountId: poke.senderId, displayName: poke.senderName });
    if (target) void pokes.quickSend(target);
  }

  /** The voice channel a poke's sender is in, when the user could join them there. */
  function pokeChannel(poke: IncomingPoke) {
    const snapshot = connections.get(poke.origin)?.view.snapshot;
    if (!voiceAvailable || connections.get(poke.origin)?.view.phase !== "online" || !snapshot) return;
    const rosters = { ...snapshot.channelMembers, ...(snapshot.channelId ? { [snapshot.channelId]: snapshot.members } : {}) };
    const channelId = Object.keys(rosters).find((id) => rosters[id]?.some((member) => member.accountId === poke.senderId));
    if (!channelId || channelId === snapshot.channelId) return;
    return snapshot.channels.find((channel) => channel.id === channelId);
  }

  function joinPokeChannel(poke: IncomingPoke) {
    const channel = pokeChannel(poke);
    if (!channel) return;
    focusServer(poke.origin);
    roomView = "chat";
    selectedChannelId = channel.id;
    pokes.dismiss(poke.key);
    // A password-protected channel opens so the user can join it with the usual password prompt.
    openWorkspace(channel.passwordRequired ? "channels" : mobilePane);
    if (!channel.passwordRequired) void runFor(poke.origin, "join", "join_channel", { channelId: channel.id, password: null });
  }

  function showConnectionInfo(connectionId: string) {
    if (!online || !serverOrigin || !view.snapshot) return;
    connectionInfo = { origin: serverOrigin, viewerId: view.snapshot.connectionId, connectionId };
  }

  function serverActions(entry: SavedServer) {
    const actions = [];
    if (entry.origin === serverOrigin && online && view.snapshot) {
      const { connectionId } = view.snapshot;
      actions.push({ label: t("app.connectionInfo"), onSelect: () => showConnectionInfo(connectionId) });
      if (canAdminister) actions.push({ label: t("app.serverSettings"), onSelect: showServerSettings });
    }
    const saved = savedServers.find(({ origin }) => origin === entry.origin);
    if (!saved) return actions;
    const autoConnect = saved.autoConnect !== false;
    actions.push({ label: autoConnect ? t("app.disableAutoConnect") : t("app.enableAutoConnect"), onSelect: () => setAutoConnect(entry.origin, !autoConnect) });
    actions.push({ label: t("app.removeServer"), onSelect: () => {
      removingServer = entry;
      removeError = "";
      removeServerOpen = true;
    } });
    return actions;
  }

  function reorderServer(source: string, target: string, after: boolean) {
    serverOrderUpdate = serverOrderUpdate.then(async () => {
      const origins = railServers.map(({ origin }) => origin);
      if (source === target || !origins.includes(source) || !origins.includes(target)) return false;
      const next = origins.filter((origin) => origin !== source);
      next.splice(next.indexOf(target) + Number(after), 0, source);
      if (next.every((origin, index) => origin === origins[index])) return false;
      await preferences.local.put({ key: "server-order", value: next });
      serverOrder = next;
      return true;
    }).catch((error) => {
      actionError = messageFrom(error);
      return false;
    });
    return serverOrderUpdate;
  }

  function setAutoConnect(origin: string, enabled: boolean) {
    void updateSavedServers((servers) => servers.map((server) => {
      if (server.origin !== origin) return server;
      const { autoConnect: _, ...rest } = server;
      return enabled ? rest : { ...rest, autoConnect: false };
    })).catch((error) => { actionError = messageFrom(error); });
  }

  async function removeServer() {
    if (!removingServer || removing || pending || connectBusy) return;
    const { origin } = removingServer;
    const serverId = connections.get(origin)?.info?.serverId;
    removing = true;
    removeError = "";
    try {
      if (connections.has(origin) && !await disconnect(origin)) throw new Error(actionError || t("app.disconnectFailed"));
      await updateSavedServers((servers) => servers.filter((server) => server.origin !== origin));
      if (!hostedAccount) await preferences.passwords.where("origin").equals(origin).delete();
      // Another saved address can reach the same server and keeps its archive.
      const sharedId = !serverId || [...connections.values()].some((entry) => entry.origin !== origin && entry.info?.serverId === serverId);
      await forgetServerArchive(origin, sharedId ? undefined : serverId);
      await forgetServerPokes(origin, sharedId ? undefined : serverId).catch(() => {});
      pokes.forget(origin);
      removeServerOpen = false;
    } catch (error) {
      removeError = messageFrom(error);
    } finally {
      removing = false;
    }
  }
</script>

<svelte:head>
  <title>Korero.chat</title>
</svelte:head>

<svelte:window bind:innerWidth={viewport} onkeydown={handleShortcut} onkeyup={audio.talkKeyUp} onblur={audio.talkWindowBlur}
  onfocus={refreshHostedAccount} />

<Tooltip.Provider delayDuration={400} ignoreNonKeyboardFocus>
{#if import.meta.env.DEV && !(pictureInPicture && voiceConnection)}
  <div class="dev-banner" role="note">{$_("app.devBuild")}</div>
{/if}

{#if pictureInPicture && voiceConnection}
  <CallPictureInPicture origin={voiceConnection.origin} view={voiceConnection.view} />
{/if}

{#if desktopApp() && framelessDesktopWindow() && !appearance.nativeTitleBar && !(pictureInPicture && Boolean(voiceConnection))}
  <WindowTitleBar />
{/if}

<div class="shell" hidden={pictureInPicture && Boolean(voiceConnection)} data-pane={onWorkspace ? mobilePane : "room"} data-workspace={onWorkspace} data-mobile-voice={mobileVoice}
  data-contact-open={onWorkspace && roomView === "contact" && Boolean(activeContact)}
  style:--rail-width={railWidth + "px"} style:--channel-width={channelWidth + "px"}
  {@attach viewport <= 760 ? swipePanes : undefined}>
  <ServerRail servers={railServers} {identityReady} {connectBusy} {pending} {username} {me} {online} {status}
    onconnect={() => showConnect()} onselect={selectServer} ondisconnect={(origin) => { void disconnect(origin); }} onreorder={reorderServer} />
  <PaneDivider label={$_("app.resizeRail")} controls="server-rail" value={railWidth} min={180} max={railMax} resize={(value, commit) => resizePane("rail", value, commit)} />


  {@render children()}
  {#if desktopApp()}<CapturePicker />{/if}
  {#if voiceSnapshot}
    {#key voiceSnapshot.connectionId + "/" + voiceSnapshot.channelId}
      <ScreenSharing snapshot={voiceSnapshot} controlsTarget={screenShareControlsTarget}
        inlineTarget={screenShareViewerTarget} visible={Boolean(screenShareViewerTarget) && viewingVoice} />
    {/key}
  {/if}

  {#if mobileVoice}
    <div class="mobile-voice">
      <VoiceToolbar onleave={voiceConnection ? leaveVoice : undefined} />
    </div>
  {/if}
  <nav class="mobile-nav" aria-label={$_("app.workspaceNav")}>
    <button aria-current={onWorkspace && mobilePane === "servers" ? "page" : undefined} onclick={() => openWorkspace("servers")}><Server size={18} /> {$_("app.navServers")}</button>
    <button aria-current={onWorkspace && mobilePane === "channels" ? "page" : undefined} onclick={() => openWorkspace("channels")}><ListTree size={18} /> {$_("app.navChannels")}</button>
    <button aria-current={onWorkspace && mobilePane === "room" && roomView === "chat" ? "page" : undefined} onclick={showChat}><AudioLines size={18} /> {$_("app.navChat")}</button>
    <a href={resolve("/settings")} aria-current={!onWorkspace ? "page" : undefined}><Settings2 size={18} /> {$_("app.navSettings")}</a>
  </nav>
</div>

<PokeBanner {pokes} showServer={connections.size > 1} {serverName} channelFor={pokeChannel}
  canPokeBack={(poke) => Boolean(pokeTargetFor(poke.origin, { accountId: poke.senderId, displayName: poke.senderName }))}
  onreply={replyToPoke} onpokeback={pokeBack} onjoin={joinPokeChannel} />

{#if pokeTarget}
  <PokeDialog {pokes} target={pokeTarget} maxLength={pokeTarget.maxLength} onclose={() => { pokeTarget = null; }} />
{/if}

{#if setup === "transfer"}
  <AccountSetup open={true} migration={{ username, origin: hostedAccount?.origin, submit: transferIdentity }}
    onlocal={async () => { setup = null; }} oncomplete={useHostedIdentity} />
{:else if setup === "hosted"}
  <AccountSetup open={true} onlocal={continueLocally} onlink={() => { setup = "link"; }} oncomplete={useHostedIdentity} />
{/if}
{#if setup === "local"}
  <LocalIdentitySetup open={true} onback={() => { setup = "hosted"; }} oncomplete={useLocalIdentity} />
{:else if setup === "link"}
  <DeviceLinkImport open={true} onback={() => { setup = "hosted"; }}
    oncomplete={(linked) => linked.kind === "local" ? useLocalIdentity(linked.profile) : useHostedIdentity(linked.result)} />
{/if}

<ConnectServerModal bind:open={connectOpen} {connectBusy} {connectError} {trustPrompt} {discovery} {accessPrompt}
  {needsPassword} {claimOwnership} {invitationRequired}
  bind:setupToken bind:serverPassword bind:serverCode bind:discoverAddress bind:remembered
  onapprove={approveTrust} onsubmitcode={submitServerCode} ondiscover={discover}
  onreset={() => resetConnect(discoverAddress)} onbacktrust={() => { trustPrompt = null; }} />

{#if connectionInfo && online && connectionInfo.origin === serverOrigin && connectionInfo.viewerId === view.snapshot?.connectionId}
  {#key connectionInfo}
    <Modal bind:open={() => true, (open) => { if (!open) connectionInfo = null; }}
      title={$_("app.connectionInfo")} description={$_("app.connectionInfoDescription")}>
      <ConnectionInfo origin={connectionInfo.origin} connectionId={connectionInfo.connectionId} />
    </Modal>
  {/key}
{/if}

<Modal bind:open={removeServerOpen} title={$_("app.removeTitle")} description={removingServer?.name ?? $_("app.removeDescription")} dismissible={!removing}>
  {#if removeError}<p class="form-error" role="alert">{removeError}</p>{/if}
  <div class="dialog-actions">
    <Button variant="outline" onclick={() => { removeServerOpen = false; }} disabled={removing}>{$_("common.cancel")}</Button>
    <Button variant="default" onclick={removeServer} disabled={removing}>{removing ? $_("app.removing") : $_("app.removeServer")}</Button>
  </div>
</Modal>

{#if desktopApp()}
  <UpdatePrompt deferred={!identityReady || setup !== null || connectOpen} />
{/if}

<TooltipHost />
</Tooltip.Provider>

{#snippet serverSettings()}
  {#if serverInfo}
    {#key serverOrigin}
      {#await import("#lib/components/server/ServerAdministration.svelte") then { default: ServerAdministration }}
        <ServerAdministration origin={serverOrigin} title={serverTitle} permissions={serverPermissions}
          extended={Boolean(serverInfo.extendedServerAdministration)}
          bannerSupported={serverInfo.bannerImageUrl !== undefined} {bannerImageUrl} onclose={showChat} />
      {:catch error}
        <div class="workspace">
          <p class="form-error" role="alert">{messageFrom(error)}</p>
          <Button onclick={showChat}>{$_("admin.backToChat")}</Button>
        </div>
      {/await}
    {/key}
  {/if}
{/snippet}
