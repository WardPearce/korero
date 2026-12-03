<script lang="ts">
  import { _ } from "#lib/i18n";
  import { HeadphoneOff, MicOff } from "@lucide/svelte";
  import Avatar from "#lib/components/Avatar.svelte";
  import type { VoiceState } from "#lib/connection/client";
  import { getWorkspace } from "#lib/workspace";
  import { memberSpeaking } from "#lib/media/own-voice.svelte";

  let { origin, view }: { origin: string; view: VoiceState } = $props();

  const maxShown = 4;
  const workspace = getWorkspace();
  const snapshot = $derived(view.snapshot);
  const channel = $derived(snapshot?.channels.find(({ id }) => id === snapshot.channelId));
  const members = $derived(snapshot?.members ?? []);
  const own = $derived(members.find(({ connectionId }) => connectionId === snapshot?.connectionId));
  const speakers = $derived(members.filter((member) => memberSpeaking(member, snapshot?.channelId ?? "", view)));
  // Profile pictures are cached for the focused server only; other servers show initials.
  const pictures = $derived(origin === workspace.serverOrigin);
</script>

<div class="call-pip" role="status" aria-live="polite">
  <header>
    <span class="call-pip-channel">{channel?.name ?? $_("call.pip.voice")}</span>
    {#if own?.deafened || own?.adminDeafened}
      <HeadphoneOff size={14} aria-label={$_("common.deafened")} />
    {:else if own?.muted || own?.adminMuted}
      <MicOff size={14} aria-label={$_("common.muted")} />
    {/if}
  </header>
  {#if speakers.length}
    <ul class="call-pip-speakers" data-count={Math.min(speakers.length, maxShown)}>
      {#each speakers.slice(0, maxShown) as member (member.connectionId)}
        <li>
          <Avatar name={member.displayName} accountId={pictures ? member.accountId : undefined} speaking />
          <span>{member.connectionId === snapshot?.connectionId ? $_("common.you") : member.displayName}</span>
        </li>
      {/each}
      {#if speakers.length > maxShown}<li class="call-pip-more">+{speakers.length - maxShown}</li>{/if}
    </ul>
  {:else}
    <p class="call-pip-quiet">{members.length === 1 ? $_("call.pip.alone") : $_("call.pip.inChannel", { count: members.length })}</p>
  {/if}
</div>
