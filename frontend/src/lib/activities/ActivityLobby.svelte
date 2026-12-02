<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Check, Clock, Crown, Eye, UserPlus } from "@lucide/svelte";
  import Avatar from "#lib/components/Avatar.svelte";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import type { ActivityDetail, ActivityGame } from "#lib/connection/client";
  import { gameAudio } from "./audio/unlock";
  import { settingLabel, settingValue } from "./labels";
  import { getActivities } from "./state.svelte";

  let { detail, game }: { detail: ActivityDetail; game: ActivityGame | undefined } = $props();
  const activities = getActivities();
  const busy = $derived(Boolean(activities.busy));
  const mySeat = $derived(detail.you.seat !== null ? detail.players[detail.you.seat] : undefined);
  const organiser = $derived(detail.players.find(({ accountId }) => accountId === detail.organiserId));
  const emptySeats = $derived(Math.max(0, (game?.maxPlayers ?? detail.players.length) - detail.players.length));
  const blocker = $derived(detail.startBlocker === "needPlayers" ? $_("activities.lobby.needPlayers")
    : detail.startBlocker === "notReady" ? $_("activities.lobby.notReadyYet")
    : detail.startBlocker === "playerAway" ? $_("activities.lobby.playerAway") : "");

  function change(key: string, value: string | number | boolean) {
    void activities.configure({ ...detail.settings, [key]: value });
  }
</script>

<section class="lobby" aria-labelledby="lobby-title">
  <h3 id="lobby-title" class="section-label">{$_("activities.lobby.seats")}</h3>
  <ul class="seats">
    {#each detail.players as player (player.accountId)}
      <li class="seat">
        <Avatar name={player.displayName} accountId={player.accountId} />
        <span class="name truncate">
          {player.displayName}
          {#if player.accountId === detail.organiserId}
            <span class="tag" title={$_("activities.header.organiser")}><Crown size={12} aria-hidden="true" /><span class="sr-only">{$_("activities.header.organiser")}</span></span>
          {/if}
          {#if detail.you.seat === player.seat}<span class="tag">{$_("activities.lobby.you")}</span>{/if}
        </span>
        <span class={["state", { ready: player.ready, away: player.away }]}>
          {#if player.away}<Clock size={14} aria-hidden="true" />{$_("activities.lobby.away")}
          {:else if player.ready}<Check size={14} aria-hidden="true" />{$_("activities.lobby.ready")}
          {:else}{$_("activities.lobby.notReady")}{/if}
        </span>
      </li>
    {/each}
    {#each Array.from({ length: emptySeats }, (_, index) => index) as index (index)}
      <li class="seat empty"><span class="placeholder" aria-hidden="true"></span><span class="name">{$_("activities.lobby.emptySeat")}</span></li>
    {/each}
  </ul>

  <div class="actions">
    {#if mySeat}
      <Button variant={mySeat.ready ? "outline" : "default"} disabled={busy || !detail.you.controlling}
        onclick={() => { gameAudio.unlock(); void activities.ready(!mySeat.ready); }}>
        {mySeat.ready ? $_("activities.lobby.markNotReady") : $_("activities.lobby.markReady")}
      </Button>
    {:else if detail.permissions.join}
      <Button disabled={busy} onclick={() => { gameAudio.unlock(); void activities.join(detail.id, "player"); }}>
        <UserPlus size={16} aria-hidden="true" /> {$_("activities.lobby.takeSeat")}
      </Button>
    {/if}
    {#if detail.permissions.spectate && !detail.you.spectator}
      <Button variant="outline" disabled={busy} onclick={() => void activities.join(detail.id, "spectator")}>
        <Eye size={16} aria-hidden="true" /> {$_("activities.lobby.watch")}
      </Button>
    {/if}
    {#if detail.permissions.configure}
      <Button disabled={busy || !detail.permissions.start} onclick={() => { gameAudio.unlock(); void activities.start(); }}>
        {$_("activities.lobby.start")}
      </Button>
    {/if}
  </div>
  {#if blocker}<p class="field-hint" role="status">{blocker}</p>
  {:else if !detail.permissions.configure && organiser}<p class="field-hint" role="status">{$_("activities.lobby.waitingForOrganiser", { name: organiser.displayName })}</p>{/if}

  {#if game?.settings.length}
    <h3 class="section-label">{$_("activities.lobby.settings")}</h3>
    <div class="settings">
      {#each game.settings as setting (setting.key)}
        {#if setting.kind === "choice"}
          <SelectField label={settingLabel(setting.key)} disabled={busy || !detail.permissions.configure}
            options={setting.options.map((option) => ({ value: String(option), label: settingValue(setting.key, option) }))}
            bind:value={() => String(detail.settings[setting.key] ?? setting.default),
              (value) => change(setting.key, typeof setting.default === "number" ? Number(value) : value)} />
        {:else}
          <Checkbox label={settingLabel(setting.key)} disabled={busy || !detail.permissions.configure}
            bind:checked={() => detail.settings[setting.key] === true, (checked) => change(setting.key, checked)} />
        {/if}
      {/each}
    </div>
    {#if !detail.permissions.configure}<p class="field-hint">{$_("activities.lobby.settingsLocked")}</p>{/if}
  {/if}
</section>

<style>
  .lobby { display: grid; gap: .75rem; width: min(100%, 34rem); margin-inline: auto; }
  .seats { display: grid; gap: .375rem; margin: 0; padding: 0; list-style: none; }
  .seat {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: .625rem;
    padding: .5rem .625rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--card);
  }
  .seat.empty { border-style: dashed; background: transparent; color: var(--muted-foreground); }
  .placeholder { width: 32px; height: 32px; border: 1px dashed var(--border); border-radius: var(--avatar-radius); }
  .name { display: inline-flex; align-items: center; gap: .375rem; font-weight: 600; }
  .tag {
    display: inline-flex;
    align-items: center;
    padding: 0 .35rem;
    border-radius: 999px;
    background: var(--muted);
    color: var(--muted-foreground);
    font-size: var(--type-caption);
    font-weight: 600;
  }
  .state { display: inline-flex; align-items: center; gap: .25rem; color: var(--muted-foreground); font-size: var(--type-small); }
  .state.ready { color: var(--success); }
  .state.away { color: var(--warning); }
  .actions { display: flex; flex-wrap: wrap; gap: .5rem; }
  .settings { display: grid; gap: .75rem; grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr)); }
</style>
