<script lang="ts">
  import { AppWindow, HeadphoneOff, Headphones, Mic, MicOff, PhoneOff, PictureInPicture2 } from "@lucide/svelte";
  import type { Attachment } from "svelte/attachments";
  import Avatar from "#lib/components/Avatar.svelte";
  import IconButton from "#lib/components/IconButton.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import type { VoiceState } from "#lib/connection/client";
  import { _ } from "#lib/i18n";
  import { memberSpeaking } from "#lib/media/own-voice.svelte";
  import { getWorkspace } from "#lib/workspace";

  let { origin, view, onleave, onshowapp, attachTitleBar, shareTarget = $bindable(), mediaControlsTarget = $bindable() }: {
    origin: string;
    view: VoiceState;
    onleave: () => void;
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
</script>

<section class={["call-view", { "call-window": onshowapp }]} aria-label={$_("call.view.label")}>
  {#if onshowapp}
    <header class="call-header" {@attach attachTitleBar}>
      <h2 class="truncate">{channel?.name ?? $_("call.pip.voice")}</h2>
      {#if deafened}<HeadphoneOff size={16} aria-label={$_("common.deafened")} />
      {:else if muted}<MicOff size={16} aria-label={$_("common.muted")} />{/if}
    </header>
  {/if}
  <ul class="call-roster" aria-label={$_("call.view.participants")}>
    {#each members as member (member.connectionId)}
      {@const speaking = memberSpeaking(member, channelId, view)}
      <li class="call-member" data-speaking={speaking && !member.afk}>
        <Avatar name={member.displayName} accountId={pictures ? member.accountId : undefined} large afk={member.afk} />
        <span class="truncate" title={member.displayName}>
          {member === own ? $_("common.you") : member.displayName}
        </span>
      </li>
    {/each}
  </ul>
  <div class="call-shares" bind:this={shareTarget}></div>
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
  .call-member > span:last-child { max-width: 100%; }
  .call-member :global([data-slot="avatar"]) { width: 5rem; height: 5rem; }
  .call-member :global([data-slot="avatar-fallback"]) { font-size: 1.75rem; }
  .call-shares { display: flex; flex: 1; flex-direction: column; min-height: 0; }
  .call-shares:not(:has(> *)) { display: none; }
  .call-view:not(:has(.call-shares > *)) .call-roster { flex: 1; max-height: none; }
</style>
