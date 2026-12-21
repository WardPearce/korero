<script lang="ts">
  import { BitsConfig, Portal } from "bits-ui";
  import { playUiSound, warmUpUiSounds } from "#lib/ui-sounds";
  import * as Tooltip from "#lib/components/ui/tooltip/index.js";
  import TooltipHost from "#lib/components/TooltipHost.svelte";
  import "../app.css";

  import { goto } from "$app/navigation";
  import { resolve } from "$app/paths";
  import { page } from "$app/state";
  import { onDestroy, onMount, untrack } from "svelte";
  import { AudioSettings, setAudioSettings } from "#lib/media/audio.svelte";
  import { ShortcutSettings, setShortcutSettings } from "#lib/media/shortcut-settings.svelte";
  import { voiceShortcutActions, type VoicePresence } from "#lib/media/voice-shortcuts";
  import { eventCode, type ShortcutEvent } from "#lib/media/talk-shortcut";
  import { DesktopVoice } from "#lib/media/desktop-voice";
  import { VoiceCues } from "#lib/media/voice-cues";
  import PaneDivider from "#lib/components/PaneDivider.svelte";
  import { defaultMemberVolume, getMemberVolumes, preferences, saveMemberVolumes, type SavedServer } from "#lib/preferences";
  import IdentitySetup, { type IdentitySetupStep } from "#lib/components/IdentitySetup.svelte";
  import { createHostedDeviceLink, createLocalDeviceLink } from "#lib/identity/device-link";
  import Modal from "#lib/components/Modal.svelte";
  import MobileNav from "#lib/components/MobileNav.svelte";
  import UpdatePrompt from "#lib/components/UpdatePrompt.svelte";
  import WindowTitleBar from "#lib/components/WindowTitleBar.svelte";
  import ConnectServerModal from "#lib/components/servers/ConnectServerModal.svelte";
  import ConnectionInfo from "#lib/components/servers/ConnectionInfo.svelte";
  import RemoveServerDialog from "#lib/components/servers/RemoveServerDialog.svelte";
  import DeleteProfileDialog from "#lib/components/servers/DeleteProfileDialog.svelte";
  import ServerSettingsPane from "#lib/components/servers/ServerSettingsPane.svelte";
  import ScreenSharing, { type CaptureSetup } from "#lib/components/media/ScreenSharing.svelte";
  import CapturePicker from "#lib/components/media/CapturePicker.svelte";
  import VoiceToolbar from "#lib/components/media/VoiceToolbar.svelte";
  import CallPictureInPicture from "#lib/components/media/CallPictureInPicture.svelte";
  import CallView from "#lib/components/media/CallView.svelte";
  import { callPip } from "#lib/media/call-pip";
  import { openCallWindow } from "#lib/media/call-window";
  import { chooseScreen } from "#lib/media/screen-media";
  import ServerRail from "#lib/components/servers/ServerRail.svelte";
  import {
    apiFor, directRequest, kickedCloseCode, messageFrom, desktopApp, offline, requestError, sendTyping, shortHost, startSession,
    type DirectMessage, type DirectMessageChange, type Snapshot, type DirectMessageReference, type Member, type MemberRequest, type ServerInfo, type VoiceState,
  } from "#lib/connection/client";
  import { runBrowserCommand } from "#lib/connection/browser-commands";
  import { NeedsAttentionError, rejoinTarget, ServerReconnects, type Rejoin } from "#lib/connection/reconnect";
  import { E2eeUnsupportedError, ServerOutdatedError } from "korero-chat/source";
  import { ConnectFlow, deviceName, fetchServerInfo } from "#lib/connection/connect-flow.svelte";
  import { framelessDesktopWindow, mobileApp, reportVoiceActive, setNativeTitleBar, voiceApp, windowControl } from "#lib/connection/platform";
  import { authenticateIdentity, getIdentity, identityError, setIdentity } from "#lib/identity/identity";
  import { archiveChange, archiveMessages, backfillContactRoutes, backfillRetainedContacts, forgetIdentityArchive,
    forgetServerArchive, updateContactPreferences, watchContactRoutes } from "#lib/chat/direct-archive";
  import { contactBlockSync } from "#lib/chat/contact-blocks";
  import { contactRouteKey, contactSession, directContacts, peerOnline, routeBlocked, type ContactRoute, type ContactSession, type DirectContact } from "#lib/chat/contact-routes";
  import { ContactVerification } from "#lib/chat/contact-verification";
  import { AccountProfile } from "#lib/identity/account-profile.svelte";
  import { HostedAccount } from "#lib/identity/hosted-account";
  import { identityModeKey, readLocalIdentity, rememberIdentityMode, type LocalProfile } from "#lib/identity/local-identity";
  import { createProfilePictureCache } from "#lib/identity/profile-picture";
  import { createCustomEmojiImageCache } from "#lib/chat/custom-emojis";
  import { browserSessions } from "#lib/connection/browser-session";
  import { certificateApproval, inspectServer, trustServer } from "#lib/connection/server-trust";
  import { applyAppearance, systemPrefersDark } from "#lib/theme";
  import { readChatDisplay, saveChatDisplay, setChatDisplay, type ChatDisplay } from "#lib/chat/chat-display";
  import { mobilePaneSwipe } from "#lib/mobile-pane-swipe";
  import { moveServer, sortByServerOrder } from "#lib/server-order";
  import { setWorkspace, type ChannelPlacement, type MobilePane, type RoomView } from "#lib/workspace";
  import PokeBanner from "#lib/components/pokes/PokeBanner.svelte";
  import PokeDialog from "#lib/components/pokes/PokeDialog.svelte";
  import { forgetAllPokes, forgetServerPokes } from "#lib/pokes/poke-log";
  import { PokeCenter, pokeAvailability, setPokes, type IncomingPoke, type PokeTarget } from "#lib/pokes/pokes.svelte";
  import { NotificationCenter, setNotifications } from "#lib/notifications/notifications.svelte";
  import { alertDirectMessages, alertMention } from "#lib/notifications/server-alerts";
  import { warmUpSpeech } from "#lib/speech/speech.svelte";
  import { _, t } from "#lib/i18n";
  import { ActivityController, setActivities } from "#lib/activities/state.svelte";
  import { watchActivityCues } from "#lib/activities/activity-cues.svelte";
  import { settingsEntryRoute } from "#lib/settings-route.svelte";

  let { children } = $props();
  const desktopVoice = new DesktopVoice(updateDesktopVoice);
  if (desktopApp()) browserSessions.useDesktopMedia((origin) => desktopVoice.adapter(origin));
  const audio = setAudioSettings(new AudioSettings(desktopVoice));
  const shortcuts = setShortcutSettings(new ShortcutSettings(audio));
  const voiceAvailable = voiceApp();
  const voiceCues = new VoiceCues();
  // The desktop app brings dropped servers back by itself and rejoins the voice channel it was in.
  const reconnects = new ServerReconnects(reconnectServer, needsAttention);
  let chatDisplay = $state.raw(readChatDisplay());
  setChatDisplay({
    get value() { return chatDisplay; },
    update(value: ChatDisplay) {
      chatDisplay = value;
      return saveChatDisplay(value);
    },
  });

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
  const profile = new AccountProfile();
  const customTitleBar = $derived(framelessDesktopWindow() && !profile.appearance.nativeTitleBar);
  let serverOrder = $state.raw<string[]>();
  let serverOrderUpdate = Promise.resolve(false);
  let appearanceRestored = $state(false);
  let username = $state("");
  let identityReady = $derived(Boolean(username));
  let setup = $state<IdentitySetupStep | null>(null);
  const connect = new ConnectFlow({
    profile,
    get username() { return username; },
    isLive,
    focus: (origin) => focusServer(origin),
    showChannels: () => openWorkspace("channels"),
    beginSession,
    reportError: (message) => { actionError = message; },
  });
  let removingServer = $state.raw<SavedServer | null>(null);
  let removeServerOpen = $state(false);
  let removing = $state(false);
  let removeError = $state("");
  /** A saved server this device cannot connect to, such as one that banned the account, whose profile is being deleted. */
  let deletingProfile = $state.raw<SavedServer | null>(null);
  let deleteProfileOpen = $state(false);
  let deleteProfileError = $state("");
  let pending = $state("");
  let memberVolumeUpdate = Promise.resolve(true);
  let actionError = $state("");
  let selectedChannelId = $state<string | null>(null);
  let mobilePane = $state<MobilePane>(typeof window !== "undefined" && mobileApp() ? "servers" : "room");
  const swipePanes = mobilePaneSwipe(() => onWorkspace ? mobilePane : "settings", (pane) => {
    if (pane === "settings") void goto(resolve(settingsEntryRoute()));
    else openWorkspace(pane);
  });
  let roomView = $state<RoomView>("chat");
  let cameraViewerTarget = $state<HTMLElement>();
  let screenShareViewerTarget = $state<HTMLElement>();
  let screenShareControlsTarget = $state<HTMLElement>();
  let callWindow = $state.raw<ReturnType<typeof openCallWindow>>();
  let inlineCallShares = $state<HTMLDivElement>();
  let popupCallShares = $state<HTMLDivElement>();
  let inlineCallMediaControls = $state<HTMLDivElement>();
  let popupCallMediaControls = $state<HTMLDivElement>();
  let cameraSetup = $state.raw<CaptureSetup>();
  let screenSetup = $state.raw<CaptureSetup>();
  let displayCapture = $state.raw<CaptureSetup>();
  const callShareTarget = $derived((callWindow ? popupCallShares : undefined) ?? (viewingVoice ? inlineCallShares : undefined));
  const callControlsTarget = $derived((callWindow ? popupCallMediaControls : undefined) ?? (viewingVoice ? inlineCallMediaControls : undefined));
  const captureSetupOpen = $derived(Boolean(cameraSetup || screenSetup));
  const mainCaptureSetupOpen = $derived(Boolean((cameraSetup && !cameraSetup.target) || (screenSetup && !screenSetup.target)));
  const displayCaptureCancelled = $derived(Boolean(displayCapture && (displayCapture !== screenSetup ||
    (displayCapture.target && displayCapture.target !== callWindow?.body))));
  let voiceToolbarTarget = $state<HTMLElement>();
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

  const syncContactBlocks = contactBlockSync({
    routes: () => contactRoutes,
    sessions: () => contactSessions,
    current: (origin, connectionId) => connections.get(origin)?.view.snapshot?.connectionId === connectionId,
    onerror: (cause) => { actionError = messageFrom(cause); },
  });
  $effect(() => { syncContactBlocks(contactRoutes, contactSessions); });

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
  const voiceInChat = $derived(mobileVoice && viewport <= 760 && onWorkspace && mobilePane === "room" && roomView === "chat" && Boolean(voiceToolbarTarget));
  // Saved servers, plus connections the user chose not to save.
  const railServers = $derived(sortByServerOrder([
    ...[...connections.keys()].filter((origin) => !profile.savedServers.some((entry) => entry.origin === origin))
      .map((origin) => ({ origin, name: serverName(origin) })),
    ...profile.savedServers.map((entry) => ({ ...entry, name: connections.get(entry.origin)?.info?.name ?? entry.name })),
  ], serverOrder).map((entry) => {
    const connection = connections.get(entry.origin);
    return {
      origin: entry.origin,
      name: entry.name,
      connected: Boolean(connection),
      attention: connection?.attention,
      phase: connection?.view.phase,
      connecting: connect.busy && connect.bookmarkOrigin === entry.origin && !connect.open,
      focused: entry.origin === serverOrigin,
      actions: serverActions(entry),
    };
  }));
  // Keep saved bookmark names in step with a server that has been renamed.
  $effect(() => {
    const renamed = profile.savedServers.flatMap((entry) => {
      const name = connections.get(entry.origin)?.info?.name;
      return name && name !== entry.name ? [{ ...entry, name }] : [];
    });
    if (!renamed.length) return;
    void profile.updateSavedServers((servers) => servers.map((entry) => {
      const renamedEntry = renamed.find(({ origin }) => origin === entry.origin);
      return renamedEntry ? { ...entry, name: renamedEntry.name } : entry;
    })).catch(() => {});
  });
  let serverTitle = $derived(serverInfo?.name ?? (serverOrigin ? shortHost(serverOrigin) : online ? $_("app.connectedServer") : $_("app.noServer")));
  let bannerImageUrl = $derived(view.snapshot?.bannerImageUrl === undefined ? serverInfo?.bannerImageUrl ?? null : view.snapshot.bannerImageUrl);
  let status = $derived($_(`app.status.${
    view.phase === "online" || view.phase === "connecting" || view.phase === "reconnecting" || view.phase === "error" ? view.phase : "offline"}`));

  setWorkspace({
    get identity() {
      const identity = getIdentity();
      if (username && identity) return { provider: profile.hostedAccount?.origin, username, publicKey: identity.publicKey };
    },
    showAccountSetup() { if (identityReady && !connect.busy && !pending && !removing) setup = "transfer"; },
    async createDeviceLink() {
      if (profile.hostedAccount) return createHostedDeviceLink(profile.hostedAccount);
      const local = await readLocalIdentity();
      if (!local) throw new Error(t("app.noIdentityToLink"));
      return createLocalDeviceLink(local);
    },
    async createAccountRecoveryCode() {
      if (!profile.hostedAccount) throw new Error(t("errors.recoveryUnsupported"));
      return profile.hostedAccount.createRecoveryCode();
    },
    signOut,
    deleteHostedAccount,
    deleteServerProfile,
    get appearance() { return profile.appearance; },
    updateAppearance: (edit) => profile.updateAppearance(edit),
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
    get cameraViewerTarget() { return cameraViewerTarget; },
    set cameraViewerTarget(value) { cameraViewerTarget = value; },
    get screenShareViewerTarget() { return screenShareViewerTarget; },
    set screenShareViewerTarget(value) { screenShareViewerTarget = value; },
    get screenShareControlsTarget() { return screenShareControlsTarget; },
    set screenShareControlsTarget(value) { screenShareControlsTarget = value; },
    get callShareViewerTarget() { return inlineCallShares; },
    set callShareViewerTarget(value) { inlineCallShares = value; },
    get callMediaControlsTarget() { return inlineCallMediaControls; },
    set callMediaControlsTarget(value) { inlineCallMediaControls = value; },
    get callPopoutOpen() { return Boolean(callWindow); },
    toggleCallPopout,
    get voiceToolbarTarget() { return voiceToolbarTarget; },
    set voiceToolbarTarget(value) { voiceToolbarTarget = value; },
    get voiceE2ee() { return Boolean(serverInfo?.voiceE2ee); },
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
      void browserSessions.session(origin).viewChannel(connectionId, channelId).catch(() => {});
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
    previewMemberVolume,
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
  watchActivityCues(activities);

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

  // Swap between the light and dark picks when the device's colour scheme changes.
  let systemDark: boolean | undefined;
  $effect(() => {
    const dark = systemPrefersDark();
    if (systemDark !== undefined && systemDark !== dark) untrack(() => { if (profile.appearance.followSystem) applyAppearance(profile.appearance); });
    systemDark = dark;
  });

  // Keep the desktop window's frame in step with the appearance preference.
  $effect(() => {
    if (desktopApp()) void setNativeTitleBar(profile.appearance.nativeTitleBar === true, appearanceRestored).catch(() => {});
  });

  onMount(() => {
    if (desktopApp()) document.documentElement.classList.add("desktop-app");
    applyAppearance(profile.appearance);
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
    const stop = watchBrowserSessions();
    const stopReconnects = reconnects.watchNetwork();
    return () => {
      stop();
      stopReconnects();
      shortcuts.dispose();
      audio.dispose();
      setIdentity();
    };
  });

  function watchBrowserSessions() {
    resolveRestored();
    if (desktopApp()) warmUpUiSounds();
    return browserSessions.watch(applyView);
  }

  async function restoreIdentityMode() {
    try {
      const hosted = await HostedAccount.restore();
      if (hosted) {
        useHostedIdentity(hosted, false);
        await profile.migrateLegacyPasswords(hosted);
        if (profile.hostedAccount === hosted.account) void connectSaved();
        return;
      }
      if (localStorage.getItem(identityModeKey) === "local") {
        const local = await readLocalIdentity();
        if (local) return useLocalIdentity(local);
      }
    } catch (error) { actionError = messageFrom(error); }
    finally { appearanceRestored = true; }
    setup = "hosted";
  }

  function useLocalIdentity(local: LocalProfile) {
    setIdentity(local.identity);
    username = local.username;
    profile.useLocal(local);
    setup = null;
    rememberIdentityMode("local");
    void connectSaved();
  }

  async function continueLocally() {
    const local = await readLocalIdentity();
    if (local) useLocalIdentity(local);
    else setup = "local";
  }

  function useHostedIdentity(session: Awaited<ReturnType<typeof HostedAccount.open>>, connectServers = true) {
    setIdentity(session.identity);
    username = session.account.username;
    profile.useHosted(session);
    setup = null;
    rememberIdentityMode("hosted");
    if (connectServers) void connectSaved();
  }

  /**
   * Disconnects every server and returns to the setup screen. A hosted account's session and cached
   * data are forgotten; a local identity stays saved on this device so "continue locally" restores it.
   */
  async function signOut() {
    const account = profile.hostedAccount;
    if (!identityReady || connect.busy || pending || removing) return false;
    if (!await runAction("disconnect", disconnectAll)) return false;
    return runAction("sign-out", async () => {
      if (account) {
        await account.signOut();
        const identity = getIdentity();
        if (identity) await forgetIdentityArchive(identity.publicKey);
        await forgetAllPokes().catch(() => {});
      }
      try { localStorage.removeItem(identityModeKey); } catch {}
      setIdentity();
      username = "";
      profile.clear();
      connect.reset("");
      connect.open = false;
      setup = "hosted";
    });
  }

  /** Deletes the hosted account at its provider, then signs out as `signOut` does. */
  async function deleteHostedAccount() {
    const account = profile.hostedAccount;
    if (!account || !identityReady || connect.busy || pending || removing) return false;
    if (!await runAction("delete-account", () => account.delete())) return false;
    return signOut();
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
    reconnects.cancel(origin);
    if (!connections.has(origin)) return;
    desktopVoice.leave(origin);
    const next = new Map(connections);
    next.delete(origin);
    connections = next;
    backfilledContactSessions.delete(origin);
  }

  function serverName(origin: string) {
    return connections.get(origin)?.info?.name ?? profile.savedServers.find((entry) => entry.origin === origin)?.name ?? shortHost(origin);
  }

  function applyView(origin: string, received: VoiceState, notify = true) {
    const entry = connections.get(origin);
    if (!entry) return;
    const previous = entry.view;
    if (desktopApp() && previous.phase === "online" && received.phase === "error" && received.closeCode !== kickedCloseCode) {
      reconnects.start(origin, rejoinTarget(previous));
    }
    // Failed attempts and their sessions starting up all read as one reconnect until it is back online.
    const state: VoiceState = reconnects.has(origin) && received.phase !== "online" ? { ...received, phase: "reconnecting" } : received;
    const channel = state.snapshot?.channelId;
    if (state.activityClosed && state.snapshot && previous.activity) {
      activities.showClosedResult(origin, state.snapshot.connectionId, previous.activity, state.activityClosed);
    }
    if (origin === serverOrigin && channel && channel !== previous.snapshot?.channelId) selectedChannelId = channel;
    if (notify) voiceCues.announce(origin, previous, state, pending === "join");
    if (notify && state.lastPoke && state.lastPoke.id !== previous.lastPoke?.id && !blocksPeer(origin, state.snapshot, state.lastPoke.senderId)) {
      pokes.receive(origin, state.lastPoke, entry.info?.serverId ?? "");
    }
    const mention = state.lastMention;
    if (notify && mention && mention.messageId !== previous.lastMention?.messageId) {
      alertMention(notifications, origin, serverName(origin), mention, state.snapshot, () => openChannelChat(origin, mention.channelId));
    }
    const archiving = archiveDirectMessages(entry, previous, state);
    const view = desktopApp() ? { ...state, ...desktopVoice.status(origin) } : state;
    setConnection(origin, { view }, false);
    const snapshot = state.snapshot;
    if (archiving && snapshot) void archiving.then((result) => {
      if (result) recordDirectArrivals(origin, entry.info?.serverId, snapshot, result.accepted, notify);
    });
    if (snapshot && state.phase === "online" && entry.info && contactIdentity) {
      backfillContacts(origin, entry.info.serverId, snapshot, contactIdentity);
      if (state.contactProof) verification.receive({ origin, serverId: entry.info.serverId, snapshot, unread: entry.unread }, state.contactProof);
    }
    if (state.directChange && snapshot) {
      for (const receive of directChangeListeners) receive(origin, snapshot.connectionId, state.directChange);
    }
    updateTalkContext();
  }

  /** Indexes the contacts reachable through a new connection, once per connection. */
  function backfillContacts(origin: string, serverId: string, snapshot: Snapshot, identity: string) {
    if (backfilledContactSessions.get(origin) === snapshot.connectionId) return;
    backfilledContactSessions.set(origin, snapshot.connectionId);
    const scope = { origin, serverId, ownerId: snapshot.account.id, connectionId: snapshot.connectionId };
    const isCurrent = () => connections.get(origin)?.view.snapshot?.connectionId === scope.connectionId;
    void backfillContactRoutes(scope, identity).then(() => {
      if (isCurrent() && snapshot.directMessages?.persistent) return backfillRetainedContacts(scope, identity, isCurrent,
        (listener) => watchDirectChanges(origin, scope.connectionId, listener));
    }).catch(() => {});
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
    if (notify) alertDirectMessages(notifications, origin, serverName(origin), serverId, incoming, snapshot,
      (accountId, displayName) => showDirectMessage({ accountId, displayName }, origin));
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

  function openChannelChat(origin: string, channelId: string) {
    if (connections.get(origin)?.view.phase !== "online") return;
    focusServer(origin);
    selectedChannelId = channelId;
    showChat();
  }

  function updateDesktopVoice(origin: string) {
    const view = connections.get(origin)?.view;
    if (!view) return;
    setConnection(origin, { view: { ...view, ...desktopVoice.status(origin) } }, false);
    updateTalkContext();
  }

  // Push-to-talk follows the server with the active voice channel, which may be in the background.
  function updateTalkContext() {
    reportVoiceActive([...connections.values()].some((entry) => Boolean(entry.view.snapshot?.channelId)));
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
    const { savedServers } = profile;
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
      await signIn(origin);
    } catch (error) {
      needsAttention(origin, error);
    }
  }

  /** Marks a server whose automatic sign-in stopped; selecting it runs the interactive flow. */
  function needsAttention(origin: string, error: unknown) {
    const message = messageFrom(error);
    setConnection(origin, { attention: message, view: { ...offline, phase: "error", error: message } }, false);
  }

  /**
   * Signs in to a server and starts its session. Throws `NeedsAttentionError` when the person has to step in, and
   * returns early if the server was removed meanwhile.
   */
  async function signIn(origin: string) {
    if (certificateApproval()) {
      const contact = await inspectServer(origin);
      const previous = (await preferences.trust.get(contact.origin))?.fingerprint;
      if (contact.origin !== origin || !(previous === contact.fingerprint || (!previous && contact.publiclyTrusted))) {
        throw new NeedsAttentionError(t("app.checkCertificate"));
      }
      if (!connections.has(origin)) return;
      await trustServer(origin, previous ?? null);
    }
    await browserSessions.select(origin);
    const info = await fetchServerInfo(origin);
    setConnection(origin, { info }, false);
    if (!info.identityAuthentication || !info.identityEnrollment || info.setupRequired) {
      throw new NeedsAttentionError(t("app.openToFinish"));
    }
    const password = info.passwordRequired ? await profile.bookmarkPassword(origin, info.serverId) : undefined;
    if (!connections.has(origin)) return;
    const login = await authenticateIdentity(origin, info.serverId, deviceName, { operation: "login", password });
    if (login.status === 401 && info.passwordRequired && !password) throw new NeedsAttentionError(t("app.enterPassword"));
    if (login.status !== 200) {
      const error = identityError(login);
      // Refusals stand until someone acts; busy or failing servers may recover.
      throw login.status >= 400 && login.status < 500 && login.status !== 408 && login.status !== 429
        ? new NeedsAttentionError(error.message) : error;
    }
    if (!connections.has(origin)) return;
    await beginSession(origin, info).catch((error) => {
      throw error instanceof ServerOutdatedError ? new NeedsAttentionError(error.message) : error;
    });
  }

  /** One reconnect attempt: signs in again, then puts the person back in the voice channel they dropped out of. */
  async function reconnectServer(origin: string, rejoin: Rejoin | null) {
    if (!connections.has(origin)) return;
    await signIn(origin);
    if (!connections.has(origin)) return;
    if (connections.get(origin)?.view.phase !== "online") throw new Error(t("errors.connectionClosed"));
    if (rejoin) await rejoinVoice(origin, rejoin).catch((error) => {
      if (error instanceof E2eeUnsupportedError) actionError = t("errors.e2eeUnsupported");
    });
  }

  /**
   * Rejoins a channel after a reconnect, unless the person has since joined voice elsewhere or lost the channel.
   * A new connection starts unmuted, so mute, deafen and AFK are restored before joining.
   */
  async function rejoinVoice(origin: string, { channelId, muted, deafened, afk }: Rejoin) {
    if ([...connections.values()].some((entry) => entry.origin !== origin && entry.view.snapshot?.channelId)) return;
    const session = browserSessions.session(origin);
    if (session.channelId || !session.state.snapshot?.channels.some(({ id }) => id === channelId)) return;
    if (muted || deafened || afk) {
      await session.setPresence({ muted: muted || undefined, deafened: deafened || undefined, afk: afk || undefined });
    }
    await browserSessions.joinChannel(origin, channelId);
  }

  async function beginSession(origin: string, info: ServerInfo) {
    await audio.load();
    const volumes = await getMemberVolumes(info.serverId).catch(() => ({}));
    setConnection(origin, { info, memberVolumes: volumes, attention: "",
      view: { ...(connections.get(origin)?.view ?? offline), phase: reconnects.has(origin) ? "reconnecting" : "connecting", error: null } });
    await startSession(origin, volumes);
  }

  function openWorkspace(pane: MobilePane) {
    mobilePane = pane;
    if (!onWorkspace) void goto(resolve("/"));
  }

  /** Whether the user can start connecting to a server right now. */
  function canConnect() {
    return identityReady && !connect.busy && !pending;
  }

  function showConnect(address = "") {
    if (canConnect()) connect.show(address);
  }

  /** A live server becomes the focus. Otherwise this runs the interactive connect flow. */
  function selectServer(origin: string) {
    if (!canConnect()) return;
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
    connect.selectBookmark(origin);
  }

  function isLive(origin: string) {
    const entry = connections.get(origin);
    return Boolean(entry && !entry.attention && ["online", "connecting", "reconnecting"].includes(entry.view.phase));
  }

  async function runAction(action: string, work: () => Promise<unknown>) {
    if (pending) return false;
    pending = action;
    actionError = "";
    try {
      await work();
      return true;
    } catch (error) {
      actionError = error instanceof E2eeUnsupportedError ? t("errors.e2eeUnsupported") : messageFrom(error);
      return false;
    } finally {
      pending = "";
    }
  }

  /** Runs a session command on the focused server. */
  function run(action: string, command: string, args?: Record<string, unknown>) {
    return runFor(serverOrigin, action, command, args);
  }

  /** Runs a session command on a specific server connection. */
  function runFor(origin: string, action: string, command: string, args?: Record<string, unknown>) {
    return runAction(action, () => {
      if (!origin) throw new Error(t("errors.connectFirst"));
      return runBrowserCommand(origin, command, args);
    });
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
    if (field === "afk" && current !== next) voiceCues.requestedAfk = next;
    const success = await runFor(voiceConnection.origin, action, "set_presence", args);
    if (field === "afk" && !success) voiceCues.requestedAfk = undefined;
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

  function toggleCallPopout() {
    if (callWindow) {
      callWindow.close();
      return;
    }
    if (!desktopApp() || !voiceConnection) return;
    actionError = "";
    callWindow = openCallWindow(t("call.popout.title"), () => { callWindow = undefined; }, customTitleBar);
    if (!callWindow) actionError = t("call.popout.error");
  }

  function showCallChannel() {
    if (!voiceConnection) return;
    focusServer(voiceConnection.origin);
    selectedChannelId = voiceSnapshot?.channelId ?? null;
    showChat();
    windowControl("focus");
  }

  $effect(() => {
    if (!voiceConnection) callWindow?.close();
  });

  $effect(() => { callWindow?.setMainCaptureSetupOpen(mainCaptureSetupOpen); });

  async function captureScreen(audio: boolean, setup: CaptureSetup) {
    if (displayCapture) throw new Error(t("screen.share.openingPicker"));
    displayCapture = setup;
    try {
      return await chooseScreen(audio, Boolean(setup.target));
    } finally {
      displayCapture = undefined;
    }
  }

  onDestroy(() => callWindow?.close());

  // Listen for shortcuts system-wide only while in a voice channel. Keys still reach other apps either way.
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

  function handleShortcut(event: ShortcutEvent) {
    if (event instanceof MouseEvent && !eventCode(event)) return;
    audio.talkKeyDown(event);
    const action = shortcuts.matchVoiceAction(event);
    if (!action || !canSetVoicePresence(action.field)) return;
    event.preventDefault();
    void setVoicePresence(action.field, action.value);
  }

  /** Keeps a bound mouse side button from also navigating back or forward. */
  function holdSideButton(event: MouseEvent) {
    if (eventCode(event) && shortcuts.binds(event)) event.preventDefault();
  }

  function handleShortcutRelease(event: MouseEvent) {
    holdSideButton(event);
    if (eventCode(event)) audio.talkKeyUp(event);
  }

  function reorderChannel(channelId: string, targetId: string, placement: ChannelPlacement, parentId?: string | null) {
    return runAction("channel-order", async () => {
      const response = await apiFor(serverOrigin).channels.order.patch({ channelId, targetId, placement, parentId });
      if (response.error) throw requestError(response.error);
    });
  }

  function memberAction(request: MemberRequest) {
    const origin = serverOrigin;
    return runAction(request.kind, () => browserSessions.session(origin).memberAction(request));
  }

  async function requestTalk(options?: { message?: string; cancel?: boolean }) {
    const connection = voiceConnection;
    if (!connection) return false;
    const origin = connection.origin;
    const message = options?.message?.trim();
    return runAction("requestTalk", async () => {
      const session = browserSessions.session(origin);
      if (options?.cancel) await session.cancelTalkRequest();
      else await session.requestTalk(message || undefined);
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
        browserSessions.session(origin).setMemberVolume(accountId, level);
        if (!isCurrentServer()) return false;
        const next = { ...memberVolumes };
        if (level === defaultMemberVolume) delete next[accountId];
        else next[accountId] = level;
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

  function previewMemberVolume(accountId: string, level: number) {
    const origin = serverOrigin;
    if (view.phase !== "online" || pending === "disconnect") return;
    browserSessions.session(origin).setMemberVolume(accountId, level);
  }

  async function disconnect(origin = serverOrigin) {
    if (connect.busy || !origin) return false;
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
    await browserSessions.disconnect(origin);
  }

  async function disconnectAll() {
    await Promise.all([...connections.keys()].map(disconnectServer));
  }

  function showServerSettings() {
    if (!canAdminister || connect.busy || pending) return;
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

  /** The poke's sender, as someone to poke back. */
  function pokeSender(poke: IncomingPoke) {
    return pokeTargetFor(poke.origin, { accountId: poke.senderId, displayName: poke.senderName });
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
    const target = pokeSender(poke);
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
    const saved = profile.savedServers.find(({ origin }) => origin === entry.origin);
    if (!saved) return actions;
    const autoConnect = saved.autoConnect !== false;
    actions.push({ label: autoConnect ? t("app.disableAutoConnect") : t("app.enableAutoConnect"), onSelect: () => setAutoConnect(entry.origin, !autoConnect) });
    actions.push({ label: t("app.removeServer"), onSelect: () => {
      removingServer = entry;
      removeError = "";
      removeServerOpen = true;
    } });
    // Connected accounts delete their profile from Account settings. Signing in fails while banned, so it is offered here.
    const connection = connections.get(entry.origin);
    if (connection?.info && !connection.view.snapshot) {
      actions.push({ label: t("settings.account.deleteProfile"), onSelect: () => {
        deletingProfile = entry;
        deleteProfileError = "";
        deleteProfileOpen = true;
      } });
    }
    return actions;
  }

  function reorderServer(source: string, target: string, after: boolean) {
    serverOrderUpdate = serverOrderUpdate.then(async () => {
      const next = moveServer(railServers.map(({ origin }) => origin), source, target, after);
      if (!next) return false;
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
    void profile.updateSavedServers((servers) => servers.map((server) => {
      if (server.origin !== origin) return server;
      const { autoConnect: _, ...rest } = server;
      return enabled ? rest : { ...rest, autoConnect: false };
    })).catch((error) => { actionError = messageFrom(error); });
  }

  async function removeServer() {
    if (!removingServer || removing || pending || connect.busy) return;
    removing = true;
    removeError = "";
    try {
      await forgetServer(removingServer.origin);
      removeServerOpen = false;
    } catch (error) {
      removeError = messageFrom(error);
    } finally {
      removing = false;
    }
  }

  /** Disconnects a server and removes its bookmark, saved password, message archive and pokes. */
  async function forgetServer(origin: string) {
    const serverId = connections.get(origin)?.info?.serverId;
    if (connections.has(origin) && !await disconnect(origin)) throw new Error(actionError || t("app.disconnectFailed"));
    await profile.updateSavedServers((servers) => servers.filter((server) => server.origin !== origin));
    await profile.forgetServerPasswords(origin);
    // Another saved address can reach the same server and keeps its archive.
    const sharedId = !serverId || [...connections.values()].some((entry) => entry.origin !== origin && entry.info?.serverId === serverId);
    await forgetServerArchive(origin, sharedId ? undefined : serverId);
    await forgetServerPokes(origin, sharedId ? undefined : serverId).catch(() => {});
    pokes.forget(origin);
  }

  /** Deletes the account on a server this device cannot sign in to, by proving the identity, then forgets the server. */
  async function deleteProfileByIdentity() {
    const entry = deletingProfile;
    const serverId = entry && connections.get(entry.origin)?.info?.serverId;
    if (!entry || !serverId || removing || pending || connect.busy) return;
    removing = true;
    deleteProfileError = "";
    try {
      await browserSessions.select(entry.origin);
      const result = await authenticateIdentity(entry.origin, serverId, deviceName, { operation: "delete" });
      if (result.status !== 200) throw identityError(result);
      await forgetServer(entry.origin);
      deleteProfileOpen = false;
    } catch (error) {
      deleteProfileError = messageFrom(error);
    } finally {
      removing = false;
    }
  }

  /** Deletes the account on the focused server, which closes its connection there, then forgets the server. */
  async function deleteServerProfile() {
    const origin = serverOrigin;
    if (!origin || removing || pending || connect.busy) return false;
    removing = true;
    actionError = "";
    try {
      const result = await apiFor(origin).account.delete();
      if (result.error) throw requestError(result.error);
      await forgetServer(origin);
      return true;
    } catch (error) {
      actionError = messageFrom(error);
      return false;
    } finally {
      removing = false;
    }
  }
</script>

<svelte:head>
  <title>Korero.chat</title>
</svelte:head>

<svelte:window bind:innerWidth={viewport} onkeydown={handleShortcut} onkeyup={audio.talkKeyUp} onblur={audio.talkWindowBlur}
  onmousedown={handleShortcut} onmouseup={handleShortcutRelease} onauxclick={holdSideButton}
  onfocus={() => profile.refresh()} />

<Tooltip.Provider delayDuration={400} ignoreNonKeyboardFocus>
{#if import.meta.env.DEV && !(pictureInPicture && voiceConnection)}
  <div class="dev-banner" role="note">{$_("app.devBuild")}</div>
{/if}

{#if pictureInPicture && voiceConnection}
  <CallPictureInPicture origin={voiceConnection.origin} view={voiceConnection.view} />
{/if}

{#if customTitleBar && !(pictureInPicture && Boolean(voiceConnection))}
  <WindowTitleBar />
{/if}

<div class="shell" hidden={pictureInPicture && Boolean(voiceConnection)} data-pane={onWorkspace ? mobilePane : "room"} data-workspace={onWorkspace} data-mobile-voice={mobileVoice}
  data-contact-open={onWorkspace && roomView === "contact" && Boolean(activeContact)}
  style:--rail-width={railWidth + "px"} style:--channel-width={channelWidth + "px"}
  {@attach viewport <= 760 ? swipePanes : undefined}>
  <ServerRail servers={railServers} {identityReady} connectBusy={connect.busy} {pending} {username} {me} {online} {status}
    onconnect={() => showConnect()} onselect={selectServer} ondisconnect={(origin) => { void disconnect(origin); }} onreorder={reorderServer} />
  <PaneDivider label={$_("app.resizeRail")} controls="server-rail" value={railWidth} min={180} max={railMax} resize={(value, commit) => resizePane("rail", value, commit)} />


  {@render children()}
  {#if desktopApp()}<CapturePicker target={displayCapture?.target} cancelled={displayCaptureCancelled} />{/if}
  {#if voiceSnapshot}
    {#key voiceSnapshot.connectionId + "/" + voiceSnapshot.channelId}
      {#if desktopApp() || (cameraViewerTarget && viewingVoice)}
        <ScreenSharing source="camera" snapshot={voiceSnapshot} controlsTarget={screenShareControlsTarget}
          inlineTarget={cameraViewerTarget} expandedTarget={callShareTarget} visible={Boolean(cameraViewerTarget) && viewingVoice}
          {callControlsTarget} callControlsDisabled={captureSetupOpen} callPopupBody={callWindow?.body} bind:setup={cameraSetup} />
      {/if}
      <ScreenSharing snapshot={voiceSnapshot} controlsTarget={screenShareControlsTarget}
        inlineTarget={screenShareViewerTarget} expandedTarget={callShareTarget} visible={Boolean(screenShareViewerTarget) && viewingVoice}
        {callControlsTarget} callControlsDisabled={captureSetupOpen} callPopupBody={callWindow?.body} bind:setup={screenSetup} {captureScreen} />
    {/key}
  {/if}
  {#if callWindow && voiceConnection}
    <Portal to={callWindow.body}>
      <BitsConfig defaultPortalTo={callWindow.body}>
        <CallView origin={voiceConnection.origin} view={voiceConnection.view} onleave={leaveVoice}
          onshowapp={showCallChannel} attachTitleBar={callWindow.attachTitleBar}
          bind:shareTarget={popupCallShares} bind:mediaControlsTarget={popupCallMediaControls} />
      </BitsConfig>
    </Portal>
  {/if}

  {#if mobileVoice}
    <!-- On a phone's chat pane the toolbar sits above the composer instead of below it. -->
    <Portal to={voiceToolbarTarget ?? "body"} disabled={!voiceInChat}>
      <div class="mobile-voice" class:in-chat={voiceInChat}>
        <VoiceToolbar onleave={voiceConnection ? leaveVoice : undefined} />
      </div>
    </Portal>
  {/if}
  <MobileNav {onWorkspace} pane={mobilePane} {roomView} onopen={openWorkspace} onchat={showChat} />
</div>

<PokeBanner {pokes} showServer={connections.size > 1} {serverName} channelFor={pokeChannel}
  canPokeBack={(poke) => Boolean(pokeSender(poke))}
  onreply={replyToPoke} onpokeback={pokeBack} onjoin={joinPokeChannel} />

{#if pokeTarget}
  <PokeDialog {pokes} target={pokeTarget} maxLength={pokeTarget.maxLength} onclose={() => { pokeTarget = null; }} />
{/if}

<IdentitySetup bind:step={setup} {username} provider={profile.hostedAccount?.origin}
  transfer={(provider, name, password) => profile.transfer(provider, name, password)}
  oncontinuelocally={continueLocally} onhosted={useHostedIdentity} onlocal={useLocalIdentity} />

<ConnectServerModal bind:open={connect.open} connectBusy={connect.busy} connectVerifying={connect.verifying} connectError={connect.error} trustPrompt={connect.trustPrompt}
  discovery={connect.discovery} accessPrompt={connect.accessPrompt} needsPassword={connect.needsPassword}
  claimOwnership={connect.claimOwnership} invitationRequired={connect.invitationRequired}
  bind:setupToken={connect.setupToken} bind:serverPassword={connect.serverPassword} bind:serverCode={connect.serverCode}
  bind:discoverAddress={connect.address} bind:remembered={connect.remembered}
  onapprove={connect.approveTrust} onsubmitcode={connect.submitCode} ondiscover={connect.submitAddress}
  onreset={() => connect.reset()} onbacktrust={() => { connect.trustPrompt = null; }} />

{#if connectionInfo && online && connectionInfo.origin === serverOrigin && connectionInfo.viewerId === view.snapshot?.connectionId}
  {#key connectionInfo}
    <Modal bind:open={() => true, (open) => { if (!open) connectionInfo = null; }}
      title={$_("app.connectionInfo")} description={$_("app.connectionInfoDescription")}>
      <ConnectionInfo origin={connectionInfo.origin} connectionId={connectionInfo.connectionId} />
    </Modal>
  {/key}
{/if}

<RemoveServerDialog bind:open={removeServerOpen} name={removingServer?.name} {removing} error={removeError} onremove={removeServer} />
{#if deletingProfile}
  <DeleteProfileDialog bind:open={deleteProfileOpen} name={deletingProfile.name} deleting={removing} error={deleteProfileError}
    ondelete={deleteProfileByIdentity} />
{/if}

{#if desktopApp()}
  <UpdatePrompt deferred={!identityReady || setup !== null || connect.open} />
{/if}

<TooltipHost />
</Tooltip.Provider>

{#snippet serverSettings()}
  {#if serverInfo}
    {#key serverOrigin}
      <ServerSettingsPane origin={serverOrigin} info={serverInfo} title={serverTitle} permissions={serverPermissions}
        {bannerImageUrl} onclose={showChat} />
    {/key}
  {/if}
{/snippet}
