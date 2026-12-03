<script lang="ts">
  import { _ } from "#lib/i18n";
  import { LockKeyhole, Pencil, X } from "@lucide/svelte";
  import DirectMessages from "#lib/components/chat/DirectMessages.svelte";
  import ContactConversation from "#lib/components/chat/ContactConversation.svelte";
  import ChatView from "#lib/components/chat/ChatView.svelte";
  import IconButton from "#lib/components/IconButton.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import PaneDivider from "#lib/components/PaneDivider.svelte";
  import ChannelForm from "#lib/components/server/ChannelForm.svelte";
  import ChannelPane from "#lib/components/server/ChannelPane.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import type { Channel } from "#lib/connection/client";
  import { voiceApp } from "#lib/connection/platform";
  import { forgetPassword, getSavedPassword, savePassword } from "#lib/preferences";
  import { getWorkspace } from "#lib/workspace";
  import ActivityBrowser from "#lib/activities/ActivityBrowser.svelte";
  import ActivityPane from "#lib/activities/ActivityPane.svelte";
  import ActivityResults from "#lib/activities/ActivityResults.svelte";
  import { getActivities } from "#lib/activities/state.svelte";

  const workspace = getWorkspace();
  const activities = getActivities();
  const voiceAvailable = voiceApp();
  const { run } = workspace;
  const view = $derived(workspace.view);
  const pending = $derived(workspace.pending);
  const actionError = $derived(workspace.actionError);
  const closedResult = $derived(activities.closedResult);
  let createChannelOpen = $state(false);
  let editingChannel = $state.raw<Channel | null>(null);
  let channelFooter = $state<HTMLDivElement>();
  let passwordOpen = $state(false);
  let channelPassword = $state("");
  let joining = $state.raw<{ channel: Channel; connectionId: string } | null>(null);
  let deleteChannelOpen = $state(false);
  let deletingChannel = $state.raw<{ channel: Channel; connectionId: string } | null>(null);

  let snapshot = $derived(view.snapshot);
  let online = $derived(view.phase === "online");
  let activeChannel = $derived(snapshot?.channels.find((channel) => channel.id === snapshot?.channelId));
  let channelsById = $derived(new Map(snapshot?.channels.map((channel) => [channel.id, channel])));

  function attachFooter(element: HTMLDivElement) {
    channelFooter = element;
    return () => {
      if (channelFooter === element) channelFooter = undefined;
    };
  }

  async function joinChannel(channel: Channel) {
    workspace.roomView = "chat";
    workspace.selectedChannelId = channel.id;
    // Joining voice keeps mobile on the current pane; only the chat button opens the chat room.
    workspace.actionError = "";
    const connectionId = snapshot?.connectionId;
    if (!online || !connectionId || pending || activeChannel?.id === channel.id) return;
    if (!channel.passwordRequired) {
      await run("join", "join_channel", { channelId: channel.id, password: null });
      return;
    }

    const { serverOrigin, serverId } = workspace;
    const saved = await getSavedPassword(serverOrigin, serverId, channel.id).catch(() => undefined);
    if (connectionId !== snapshot?.connectionId || workspace.selectedChannelId !== channel.id || !online || pending) return;
    if (saved) {
      if (await run("join", "join_channel", { channelId: channel.id, password: saved })) return;
      // Older servers use the generic FORBIDDEN message for a rejected password.
      const message = actionError.replace(/^FORBIDDEN: /, "");
      if (message !== "Incorrect channel password." && message !== "Operation not permitted") return;
      void forgetPassword(serverOrigin, serverId, channel.id, saved).catch(() => {});
    }

    if (connectionId !== snapshot?.connectionId) return;
    joining = { channel, connectionId };
    channelPassword = "";
    passwordOpen = true;
  }

  async function submitPassword(event: SubmitEvent) {
    event.preventDefault();
    if (!joining || joining.connectionId !== snapshot?.connectionId || !online) return;
    const { serverOrigin, serverId } = workspace;
    const { id } = joining.channel;
    const password = channelPassword;
    if (await run("join", "join_channel", { channelId: id, password })) {
      passwordOpen = false;
      channelPassword = "";
      joining = null;
      void savePassword(serverOrigin, serverId, password, id).catch(() => {
        if (serverOrigin === workspace.serverOrigin) workspace.actionError = $_("home.passwordSaveError");
      });
    }
  }

  function showChannelForm(channel: Channel | null = null) {
    if (channel) {
      workspace.roomView = "chat";
      workspace.selectedChannelId = channel.id;
      workspace.mobilePane = "room";
      workspace.actionError = "";
    } else {
      if (workspace.roomView === "channelSettings") workspace.roomView = "chat";
      workspace.actionError = "";
    }
    editingChannel = channel;
    if (channel) workspace.roomView = "channelSettings";
    else createChannelOpen = true;
  }

  function closeChannelSettings() {
    if (workspace.roomView === "channelSettings") workspace.roomView = "chat";
  }

  function channelSaved() {
    createChannelOpen = false;
    closeChannelSettings();
  }

  function confirmChannelDeletion(channel: Channel) {
    if (!snapshot) return;
    workspace.actionError = "";
    deletingChannel = { channel, connectionId: snapshot.connectionId };
    deleteChannelOpen = true;
  }

  async function deleteChannel() {
    if (!online || !deletingChannel || deletingChannel.connectionId !== snapshot?.connectionId) return;
    const { id } = deletingChannel.channel;
    if (!channelsById.get(id)?.canDelete) return;
    const { serverOrigin, serverId } = workspace;
    if (await run("channel-delete", "delete_channel", { channelId: id })) {
      deleteChannelOpen = false;
      deletingChannel = null;
      void forgetPassword(serverOrigin, serverId, id).catch(() => {});
    }
  }
</script>

<ChannelPane
  onjoin={joinChannel}
  oncreate={() => showChannelForm()}
  onedit={showChannelForm}
  ondelete={confirmChannelDeletion}
  onfooter={attachFooter}
/>

<PaneDivider label={$_("home.resizeTree")} controls="channel-pane" value={workspace.channelWidth} min={222} max={workspace.channelMax} resize={workspace.resizeChannel} />

<main class="room-pane" style:position="relative">
  {#if closedResult}
    <div class="activity-result"><ActivityResults detail={closedResult} /></div>
  {/if}
  {#if workspace.serverSettings}
    {@render workspace.serverSettings()}
  {:else if workspace.roomView === "contact" && workspace.contact}
    {#key workspace.contact.key}
      <ContactConversation contact={workspace.contact} />
    {/key}
  {:else if workspace.roomView === "directMessages" && online && snapshot?.directMessages && workspace.serverId}
    {#key snapshot.connectionId}
      <DirectMessages />
    {/key}
  {:else if workspace.roomView === "channelSettings" && editingChannel}
    <header class="workspace-header">
      <div class="heading-icon"><Pencil size={19} aria-hidden="true" /></div>
      <div class="flex-content">
        <div class="breadcrumb truncate">{editingChannel.name}</div>
        <h2 tabindex="-1" {@attach (heading) => heading.focus()}>{$_("home.channelSettings")}</h2>
      </div>
      <IconButton label={$_("admin.backToChat")} disabled={pending === "channel-save"} onclick={closeChannelSettings}><X size={18} aria-hidden="true" /></IconButton>
    </header>
    <div class="workspace">
      {#key editingChannel.id}
        <ChannelForm editing={editingChannel} onsaved={channelSaved} />
      {/key}
    </div>
  {:else}
    {#if activities.visible}<ActivityPane />{/if}
    <!-- Chat stays mounted behind an open activity, so drafts, scroll position and camera controls survive. -->
    <div class="chat-layer" data-hidden={activities.visible ? "" : undefined} inert={activities.visible} aria-hidden={activities.visible || undefined}>
      <ChatView onjoin={joinChannel} onedit={showChannelForm} footer={channelFooter} />
    </div>
  {/if}
</main>

<ActivityBrowser />

<style>
  .activity-result { padding: var(--ui-gap); }
  .chat-layer { display: flex; flex: 1; flex-direction: column; min-width: 0; min-height: 0; }
  .chat-layer[data-hidden] { position: absolute; inset: 0; visibility: hidden; content-visibility: hidden; pointer-events: none; }
</style>


<Modal bind:open={() => passwordOpen && joining?.connectionId === snapshot?.connectionId, (open) => {
  passwordOpen = open;
  if (!open) { channelPassword = ""; joining = null; }
}} title={joining ? $_("home.joinNamed", { name: joining.channel.name }) : $_("home.joinChannel")} description={$_("home.passwordPrompt")} dismissible={pending !== "join"}>
  {#snippet icon()}<LockKeyhole size={21} />{/snippet}
  {#if actionError}<p class="form-error" role="alert">{actionError}</p>{/if}
  <form class="dialog-form" onsubmit={submitPassword}>
    <label>{$_("channelForm.password")}<Input type="password" required maxlength={128} bind:value={channelPassword} /></label>
    <Button variant="default" type="submit" disabled={Boolean(pending)}>{pending === "join" ? $_("home.joining") : voiceAvailable ? $_("channel.joinVoice") : $_("home.joinChannel")}</Button>
  </form>
</Modal>

<Modal bind:open={() => deleteChannelOpen && deletingChannel?.connectionId === snapshot?.connectionId, (open) => { deleteChannelOpen = open; }}
  title={$_("home.deleteTitle")} description={deletingChannel ? $_("home.deleteNamed", { name: deletingChannel.channel.name }) : $_("home.deleteDescription")}
  dismissible={pending !== "channel-delete"}>
  {#if actionError}<p class="form-error" role="alert">{actionError}</p>{/if}
  <div class="dialog-actions">
    <Button variant="outline" disabled={pending === "channel-delete"} onclick={() => { deleteChannelOpen = false; }}>{$_("common.cancel")}</Button>
    <Button variant="destructive" disabled={Boolean(pending) || !deletingChannel || !channelsById.get(deletingChannel.channel.id)?.canDelete}
      onclick={deleteChannel}>{pending === "channel-delete" ? $_("chat.message.deleting") : $_("channelPane.delete")}</Button>
  </div>
</Modal>

{#if createChannelOpen}
  <Modal bind:open={createChannelOpen} title={$_("home.createTitle")} description={$_("home.createDescription")} dismissible={pending !== "channel-save"}>
    <ChannelForm editing={null} onsaved={channelSaved} />
  </Modal>
{/if}
