<script lang="ts">
  import { AppWindow, HeadphoneOff, Headphones, Mic, MicOff, PhoneOff, PictureInPicture2, Shield } from "@lucide/svelte";
  import { untrack } from "svelte";
  import type { Attachment } from "svelte/attachments";
  import Avatar from "#lib/components/Avatar.svelte";
  import IconButton from "#lib/components/IconButton.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import type { VoiceState } from "#lib/connection/client";
  import { _ } from "#lib/i18n";
  import type { Member, VoicePeer } from "korero-chat/source";
  import { channelEncryption } from "#lib/media/e2ee/channel-encryption";
  import MemberSafetyCode from "./MemberSafetyCode.svelte";
  import { memberSpeaking } from "#lib/media/own-voice.svelte";
  import { getWorkspace } from "#lib/workspace";

  let { origin, view, onleave, controls = true, onshowapp, attachTitleBar, shareTarget = $bindable(), mediaControlsTarget = $bindable() }: {
    origin: string;
    view: VoiceState;
    onleave: () => void;
    controls?: boolean;
    onshowapp?: () => void;
    attachTitleBar?: Attachment<HTMLElement>;
    shareTarget?: HTMLDivElement;
    mediaControlsTarget?: HTMLDivElement;
  } = $props();

  const workspace = getWorkspace();
  const snapshot = $derived(view.snapshot);
  const channelId = $derived(snapshot?.channelId ?? "");
  const channel = $derived(snapshot?.channels.find(({ id }) => id === channelId));
  const roster = $derived(snapshot?.members ?? []);
  const own = $derived(roster.find(({ connectionId }) => connectionId === snapshot?.connectionId));
  const members = $derived(own ? [own, ...roster.filter((member) => member !== own)] : roster);
  const pictures = $derived(origin === workspace.serverOrigin);
  const deafened = $derived(Boolean(own?.deafened || own?.adminDeafened));
  const cannotTalk = $derived(own?.canTalk === false);
  const muted = $derived(Boolean(own?.muted || own?.adminMuted || deafened || cannotTalk));
  const connectionId = $derived(snapshot?.connectionId);
  const encryption = $derived(channel?.e2ee && connectionId ? channelEncryption(connectionId) : undefined);
  const keyring = $derived(encryption?.keyring);
  const scope = $derived(encryption?.safetyScope);
  const callKey = $derived(JSON.stringify([origin, channelId, connectionId, scope?.identity.publicKey]));
  const memberKey = (member: Member) => JSON.stringify([member.connectionId, member.accountId, member.publicKey]);
  let deadlineScope = "";
  let deadlines = $state.raw(new Map<string, number>());
  let peers = $state.raw<ReadonlyMap<string, Readonly<VoicePeer>>>(new Map());
  let now = $state(Date.now());

  $effect(() => {
    const ring = keyring;
    function update() {
      peers = ring?.peers ?? new Map();
      now = Date.now();
    }
    update();
    return ring?.onChange(update);
  });

  $effect(() => {
    const previous = deadlineScope === callKey ? untrack(() => deadlines) : new Map<string, number>();
    deadlineScope = callKey;
    const started = Date.now();
    deadlines = new Map(roster.filter((member) => channel?.e2ee && member.connectionId !== connectionId)
      .map((member) => {
        const id = memberKey(member);
        return [id, previous.get(id) ?? started + 5000];
      }));
    now = started;
  });

  $effect(() => {
    const next = Math.min(...[...deadlines.values()].filter((deadline) => deadline > now));
    if (!Number.isFinite(next)) return;
    const timeout = setTimeout(() => { now = Date.now(); }, Math.max(0, next - Date.now()));
    return () => clearTimeout(timeout);
  });

  function memberIsCurrent(expectedCall: string, member: Member, changed = false) {
    const id = memberKey(member);
    if (callKey !== expectedCall || !roster.some((candidate) => memberKey(candidate) === id)) return false;
    if (roster.some((candidate) => candidate.accountId === member.accountId &&
      candidate.publicKey && candidate.publicKey !== member.publicKey)) return false;
    const peer = keyring?.peers.get(member.connectionId);
    if (!peer || peer.accountId !== member.accountId || peer.publicKey !== member.publicKey) return false;
    return changed ? peer.trust === "changed" : peer.trust === "known" || peer.trust === "new";
  }
</script>

<section class={["call-view", { "call-window": onshowapp }]} aria-label={$_("call.view.label")}>
  {#if onshowapp}
    <header class="call-header" {@attach attachTitleBar}>
      <h2 class="truncate">{channel?.name ?? $_("call.pip.voice")}</h2>
      {#if deafened}<HeadphoneOff size={16} aria-label={$_("common.deafened")} />
      {:else if muted}<MicOff size={16} aria-label={$_("common.muted")} />{/if}
    </header>
  {/if}
  {#if channel?.e2ee}
    <span class="encrypted-status"><Shield size={14} aria-hidden="true" />{$_("call.encrypted")}</span>
  {/if}
  <ul class="call-roster" aria-label={$_("call.view.participants")}>
    {#each members as member (member.connectionId)}
      {@const speaking = memberSpeaking(member, channelId, view)}
      {@const currentPeer = keyring && peers.get(member.connectionId)}
      {@const peer = currentPeer?.publicKey === member.publicKey && currentPeer?.accountId === member.accountId ? currentPeer : undefined}
      {@const expectedCall = callKey}
      <li class="call-member" data-speaking={speaking && !member.afk}>
        <Avatar name={member.displayName} accountId={pictures ? member.accountId : undefined} large afk={member.afk} />
        <span class="member-name truncate" title={member.displayName}>
          {member === own ? $_("common.you") : member.displayName}
        </span>
        {#if peer?.trust === "changed"}
          <span class="font-medium">{$_("call.keyChanged")}</span>
          <p class="key-warning" role="alert">{$_("call.keyChangedBanner", { name: member.displayName })}</p>
          {#if member.accountId !== scope?.ownId}
            <Button type="button" variant="outline" size="sm" onclick={() => {
              if (memberIsCurrent(expectedCall, member, true)) keyring?.trustNewKey(member.connectionId, peer.accountId, peer.publicKey);
            }}>
              {$_("call.trustNewKey")}
            </Button>
          {/if}
        {:else if peer?.trust === "conflict"}
          <span class="font-medium">{$_("call.keyConflict")}</span>
          <p class="key-warning" role="alert">{$_("call.keyConflictBanner", { name: member.displayName })}</p>
        {:else}
          {#if peer && scope && member.accountId !== scope.ownId && member.publicKey !== scope.identity.publicKey}
            {#key JSON.stringify([expectedCall, memberKey(member)])}
              <MemberSafetyCode {...scope} {member} callKey={expectedCall} isCurrent={memberIsCurrent} />
            {/key}
          {/if}
          {#if !peer?.hasKey && now >= (deadlines.get(memberKey(member)) ?? Infinity)}
            <span class="text-muted-foreground" role="status">{$_("call.waitingForKeys")}</span>
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
  <div class="call-shares" bind:this={shareTarget}></div>
  {#if controls}
    <footer class="call-controls" aria-label={$_("voice.controls")}>
      <IconButton label={cannotTalk ? $_("voice.cannotTalk") : own?.muted ? $_("voice.unmute") : $_("voice.mute")}
        disabled={cannotTalk || !workspace.canSetVoicePresence("muted")} active={muted} class="voice-off" onclick={() => workspace.setVoicePresence("muted")}>
        {#if muted}<MicOff size={18} aria-hidden="true" />{:else}<Mic size={18} aria-hidden="true" />{/if}
      </IconButton>
      <IconButton label={own?.adminDeafened ? $_("voice.serverDeafened") : deafened ? $_("voice.undeafen") : $_("voice.deafen")}
        disabled={!workspace.canSetVoicePresence("deafened")} active={deafened} class="voice-off" onclick={() => workspace.setVoicePresence("deafened")}>
        {#if deafened}<HeadphoneOff size={18} aria-hidden="true" />{:else}<Headphones size={18} aria-hidden="true" />{/if}
      </IconButton>
      <div class="contents" bind:this={mediaControlsTarget}></div>
      {#if onshowapp}
        <IconButton label={$_("call.popout.showApp")} onclick={onshowapp}><AppWindow size={18} aria-hidden="true" /></IconButton>
      {:else}
        <IconButton label={$_("call.popout.open")} onclick={workspace.toggleCallPopout}><PictureInPicture2 size={18} aria-hidden="true" /></IconButton>
      {/if}
      <Button type="button" size="icon" variant="destructive" aria-label={$_("voice.leave")} title={$_("voice.leave")}
        disabled={Boolean(workspace.pending)} onclick={onleave}><PhoneOff size={18} aria-hidden="true" /></Button>
    </footer>
  {/if}
</section>

<style>
  .call-view { display: flex; flex: 1; flex-direction: column; min-width: 0; min-height: 0; overflow: hidden; }
  .call-window { height: 100dvh; background: var(--background); }
  .call-header, .call-controls {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    padding: 8px var(--ui-gap);
  }
  .call-header { justify-content: space-between; border-bottom: 1px solid var(--border); }
  .call-header:global(.title-bar) { padding-block: 0; padding-inline-end: 0; }
  .call-header h2 { flex: 1; min-width: 0; font-size: var(--type-small); }
  .call-controls { flex-wrap: wrap; justify-content: center; border-top: 1px solid var(--border); }
  .call-roster {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    align-content: safe center;
    max-height: 38%;
    gap: 12px;
    margin: 0;
    padding: var(--ui-gap);
    overflow: auto;
  }
  .call-member {
    display: grid;
    justify-items: center;
    align-content: center;
    gap: 12px;
    width: 14rem;
    max-width: 100%;
    min-width: 0;
    padding: 28px 20px 20px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--card);
    color: var(--card-foreground);
    font-size: var(--type-small);
    transition: border-color 120ms ease, box-shadow 120ms ease;
  }
  .call-member[data-speaking="true"] {
    border-color: var(--success);
    box-shadow: 0 0 0 1px var(--success);
  }
  .member-name { max-width: 100%; }
  .key-warning { max-width: 100%; overflow-wrap: anywhere; color: var(--muted-foreground); }
  .encrypted-status {
    display: flex;
    align-items: center;
    align-self: center;
    gap: 6px;
    margin-top: 8px;
    padding: 2px 8px;
    border: 1px solid var(--border);
    border-radius: 999px;
    color: var(--muted-foreground);
    font-size: var(--type-small);
  }
  .call-member :global([data-slot="avatar"]) { width: 5rem; height: 5rem; }
  .call-member :global([data-slot="avatar-fallback"]) { font-size: 1.75rem; }
  .call-shares { display: flex; flex: 1; flex-direction: column; min-height: 0; }
  .call-shares:not(:has(> *)) { display: none; }
  .call-view:not(:has(.call-shares > *)) .call-roster { flex: 1; max-height: none; }
</style>
