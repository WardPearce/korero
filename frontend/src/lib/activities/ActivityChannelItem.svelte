<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Eye, Gamepad2 } from "@lucide/svelte";
  import type { ActivitySummary, Channel } from "#lib/connection/client";
  import { gameClient } from "./catalog";
  import { gameName } from "./labels";

  let { activity, channel, inChannel, onopen }: {
    activity: ActivitySummary;
    channel: Channel;
    inChannel: boolean;
    onopen: () => void;
  } = $props();

  const client = $derived(gameClient(activity.gameId));
  const name = $derived(gameName(activity.gameId));
  const players = $derived(activity.competitive !== false && activity.players.length === 2 && activity.phase !== "lobby"
    ? $_("activities.tree.versus", { first: activity.players[0]!.displayName, second: activity.players[1]!.displayName })
    : activity.phase === "lobby" ? $_("activities.tree.playersCount", { count: activity.players.length, max: activity.maxPlayers })
    : activity.players.map(({ displayName }) => displayName).join(", "));
  const phase = $derived($_(`activities.phase.${activity.phase}`));
  const label = $derived($_("activities.tree.item", { game: name, status: `${phase}, ${players}` }) +
    (inChannel ? "" : ` (${$_("activities.tree.joinVoice")})`));
</script>

<li class="activity-item">
  <button type="button" class="activity-target" aria-label={label} title={inChannel ? undefined : $_("activities.tree.joinVoice")} onclick={onopen}
    data-channel={channel.id}>
    <span class="activity-icon" aria-hidden="true">{#if client}<client.icon size={14} />{:else}<Gamepad2 size={14} />{/if}</span>
    <span class="activity-text">
      <span class="activity-name">{name} <span class={["activity-phase", activity.phase]}>{phase}</span></span>
      <span class="activity-detail truncate">{players}</span>
    </span>
    {#if activity.spectatorCount}
      <span class="activity-spectators" aria-label={$_("activities.tree.spectators", { count: activity.spectatorCount })}>
        <Eye size={12} aria-hidden="true" /> {activity.spectatorCount}
      </span>
    {/if}
  </button>
</li>

<style>
  .activity-item { list-style: none; }
  .activity-target {
    display: flex;
    align-items: flex-start;
    gap: .5rem;
    width: 100%;
    margin-block: 2px;
    padding: .3rem .5rem;
    border: 1px solid color-mix(in srgb, var(--primary) 35%, var(--border));
    border-radius: var(--radius-md);
    background: color-mix(in srgb, var(--primary) 8%, transparent);
    text-align: start;
    cursor: pointer;
  }
  .activity-target:hover { background: color-mix(in srgb, var(--primary) 16%, transparent); }
  .activity-target:focus-visible { outline: var(--focus-ring); outline-offset: var(--focus-ring-offset); }
  .activity-icon { display: grid; place-items: center; width: 1.375rem; height: 1.375rem; flex: none; border-radius: var(--radius-sm);
    background: color-mix(in srgb, var(--primary) 20%, var(--muted)); color: var(--primary); }
  .activity-text { display: grid; min-width: 0; flex: 1; }
  .activity-name { font-size: var(--type-small); font-weight: 600; }
  .activity-phase { margin-inline-start: .25rem; color: var(--muted-foreground); font-size: var(--type-caption); font-weight: 500; }
  .activity-phase.playing { color: var(--success); }
  .activity-spectators { display: inline-flex; align-items: center; gap: .15rem; margin-inline-start: auto; color: var(--muted-foreground); font-size: var(--type-caption); font-weight: 500; }
  .activity-detail { display: inline-flex; align-items: center; gap: .25rem; color: var(--muted-foreground); font-size: var(--type-caption); }
</style>
