<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Eye, Gamepad2, Users } from "@lucide/svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { gameClient } from "./catalog";
  import { gameDescription, gameName } from "./labels";
  import { getActivities } from "./state.svelte";
  import { gameAudio } from "./audio/unlock";

  const activities = getActivities();
  const scope = $derived(activities.scope);
  const canStart = $derived(scope?.channel.canStartActivities === true);

  function defaults(settings: { key: string; default: string | number | boolean }[]) {
    return Object.fromEntries(settings.map(({ key, default: value }) => [key, value]));
  }
</script>

<Modal bind:open={() => activities.browserOpen && Boolean(scope), (open) => { activities.browserOpen = open; }}
  title={$_("activities.browser.title")} dismissible={!activities.busy} class="activity-browser">
  {#snippet icon()}<Gamepad2 size={21} />{/snippet}
  {#if activities.error}<p class="form-error" role="alert">{activities.error}</p>{/if}
  {#if !canStart}<p class="notice" role="status">{$_("activities.browser.cannotStart")}</p>{/if}
  {#if activities.games.length}
    <ul class="games">
      {#each activities.games as game (game.id)}
        {@const client = gameClient(game.id)}
        {@const playable = activities.playable(game.id, game.version)}
        <li class="game">
          <div class="thumbnail" data-game={game.id} aria-hidden="true">
            {#if client}<client.icon size={28} />{:else}<Gamepad2 size={28} />{/if}
          </div>
          <div class="details">
            <h3>{gameName(game.id, game.name)}</h3>
            {#if game.capabilities?.competitive === false}<p>{$_(`activities.categories.${game.category}`)} · {gameDescription(game.id, game.description)}</p>{/if}
            <p class="meta">
              <span><Users size={14} aria-hidden="true" />
                {game.minPlayers === game.maxPlayers ? $_("activities.browser.players", { count: game.maxPlayers })
                  : $_("activities.browser.playersRange", { min: game.minPlayers, max: game.maxPlayers })}</span>
              <span><Eye size={14} aria-hidden="true" />{game.spectators ? $_("activities.browser.spectators") : $_("activities.browser.noSpectators")}</span>
            </p>
            {#if !playable}<p class="field-hint">{$_("activities.browser.notAvailable")}</p>{/if}
          </div>
          <Button disabled={!canStart || !playable || Boolean(activities.busy)}
            onclick={() => { if (game.capabilities?.audio !== false) gameAudio.unlock(); void activities.create(game.id, defaults(game.settings)); }}>
            {activities.busy === "activity.create" ? $_("activities.browser.starting") : $_("activities.browser.start", { game: gameName(game.id, game.name) })}
          </Button>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="field-hint">{$_("activities.browser.none")}</p>
  {/if}
</Modal>

<style>
  .games { display: grid; gap: .75rem; margin: 0; padding: 0; list-style: none; grid-template-columns: repeat(auto-fit, minmax(min(100%, 16rem), 1fr)); }
  .game {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: .5rem .875rem;
    align-items: center;
    padding: .875rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--card);
  }
  .game :global([data-slot="button"]) { grid-column: 1 / -1; justify-self: stretch; }
  .thumbnail {
    display: grid;
    place-items: center;
    width: 3.25rem;
    height: 3.25rem;
    border-radius: var(--radius-md);
    background: color-mix(in srgb, var(--primary) 16%, var(--muted));
    color: var(--primary);
  }
  .thumbnail[data-game="tic-tac-toe"] { background: color-mix(in srgb, var(--accent) 18%, var(--muted)); color: var(--accent); }
  .thumbnail[data-game="backgammon"] { background: color-mix(in srgb, var(--secondary) 18%, var(--muted)); color: var(--secondary); }
  .details { display: grid; gap: .2rem; min-width: 0; }
  h3 { font-weight: 700; }
  .details p { color: var(--muted-foreground); font-size: var(--type-small); }
  .meta { display: flex; flex-wrap: wrap; gap: .25rem .875rem; }
  .meta span { display: inline-flex; align-items: center; gap: .3rem; }
  @container (min-width: 30rem) {
    .game { grid-template-columns: auto minmax(0, 1fr) auto; }
    .game :global([data-slot="button"]) { grid-column: auto; }
  }
</style>
