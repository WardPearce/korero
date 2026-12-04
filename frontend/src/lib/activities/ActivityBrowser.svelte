<script lang="ts">
  import { _ } from "#lib/i18n";
  import { ChevronRight, Eye, EyeOff, Gamepad2, LoaderCircle, Users } from "@lucide/svelte";
  import Modal from "#lib/components/Modal.svelte";
  import type { ActivityGame } from "korero-chat/source";
  import { gameClient } from "./catalog";
  import { gameDescription, gameName } from "./labels";
  import { getActivities } from "./state.svelte";
  import { gameAudio } from "./audio/unlock";

  const activities = getActivities();
  const scope = $derived(activities.scope);
  const canStart = $derived(scope?.channel.canStartActivities === true);
  // Competitive games come first; social and creative activities are things to do together rather than win.
  const sections = $derived([
    { key: "games", games: activities.games.filter((game) => game.capabilities?.competitive !== false) },
    { key: "together", games: activities.games.filter((game) => game.capabilities?.competitive === false) },
  ].filter(({ games }) => games.length));
  let starting = $state<string | null>(null);

  function defaults(settings: { key: string; default: string | number | boolean }[]) {
    return Object.fromEntries(settings.map(({ key, default: value }) => [key, value]));
  }

  function players(game: ActivityGame) {
    return game.minPlayers === game.maxPlayers ? $_("activities.browser.players", { count: game.maxPlayers })
      : $_("activities.browser.playersRange", { min: game.minPlayers, max: game.maxPlayers });
  }

  async function start(game: ActivityGame) {
    if (game.capabilities?.audio !== false) gameAudio.unlock();
    starting = game.id;
    try { await activities.create(game.id, defaults(game.settings)); } finally { starting = null; }
  }
</script>

<Modal bind:open={() => activities.browserOpen && Boolean(scope), (open) => { activities.browserOpen = open; }}
  title={$_("activities.browser.title")} dismissible={!activities.busy} class="activity-browser">
  {#snippet icon()}<Gamepad2 size={21} />{/snippet}
  {#if scope}<p class="intro">{$_("activities.browser.description", { channel: scope.channel.name })}</p>{/if}
  {#if activities.error}<p class="form-error" role="alert">{activities.error}</p>{/if}
  {#if !canStart}<p class="notice" role="status">{$_("activities.browser.cannotStart")}</p>{/if}
  {#each sections as section (section.key)}
    <section aria-labelledby="activity-section-{section.key}">
      <h3 id="activity-section-{section.key}" class="section-title">{$_(`activities.browser.sections.${section.key}`)}</h3>
      <ul class="games">
        {#each section.games as game (game.id)}
          {@const client = gameClient(game.id)}
          {@const playable = activities.playable(game.id, game.version)}
          {@const name = gameName(game.id, game.name)}
          {@const isStarting = starting === game.id && activities.busy === "activity.create"}
          <li>
            <button type="button" class="game" data-game={game.id} aria-label={$_("activities.browser.start", { game: name })}
              aria-describedby="activity-{game.id}-details" aria-busy={isStarting}
              disabled={!canStart || !playable || Boolean(activities.busy)} onclick={() => void start(game)}>
              <span class="head">
                <span class="thumbnail" aria-hidden="true">
                  {#if client}<client.icon size={22} />{:else}<Gamepad2 size={22} />{/if}
                </span>
                <span class="name">{name}</span>
                <span class="go" aria-hidden="true">
                  {#if isStarting}<LoaderCircle size={18} class="spin" />{:else}<ChevronRight size={18} />{/if}
                </span>
              </span>
              <span class="details" id="activity-{game.id}-details">
                <span class="description">{playable ? gameDescription(game.id, game.description) : $_("activities.browser.notAvailable")}</span>
                <span class="meta">
                  <span><Users size={13} aria-hidden="true" />{players(game)}</span>
                  <span>
                    {#if game.spectators}<Eye size={13} aria-hidden="true" />{:else}<EyeOff size={13} aria-hidden="true" />{/if}
                    {game.spectators ? $_("activities.browser.spectators") : $_("activities.browser.noSpectators")}
                  </span>
                </span>
              </span>
            </button>
            {#if isStarting}<span class="sr-only" role="status">{$_("activities.browser.starting")}</span>{/if}
          </li>
        {/each}
      </ul>
    </section>
  {:else}
    <p class="field-hint">{$_("activities.browser.none")}</p>
  {/each}
</Modal>

<style>
  :global(.app-dialog.activity-browser) { width: min(42rem, calc(100vw - 24px)); }
  .intro { margin: 0 0 1.25rem; color: var(--muted-foreground); font-size: var(--type-small); }
  .notice { margin-bottom: .75rem; }
  section + section { margin-top: 1.5rem; }
  .section-title {
    margin-bottom: .6rem;
    color: var(--muted-foreground);
    font-size: var(--type-small);
    font-weight: 600;
    letter-spacing: .04em;
    text-transform: uppercase;
  }
  .games {
    display: grid;
    gap: .625rem;
    margin: 0;
    padding: 0;
    list-style: none;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 17rem), 1fr));
  }
  .games li { display: grid; }
  .game {
    --tile: var(--primary);
    display: flex;
    flex-direction: column;
    gap: .625rem;
    width: 100%;
    padding: .875rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    /* A shade darker than the dialog so the cards stand apart from it. */
    background: var(--muted);
    color: inherit;
    text-align: start;
    cursor: pointer;
    transition: border-color .15s, transform .15s;
  }
  .game[data-game="tic-tac-toe"] { --tile: var(--accent); }
  .game[data-game="backgammon"] { --tile: var(--secondary); }
  .game[data-game="watch-party"] { --tile: var(--info); }
  .game[data-game="whiteboard"] { --tile: var(--warning); }
  .game:not(:disabled):hover { border-color: color-mix(in srgb, var(--foreground) 25%, var(--border)); }
  .game:not(:disabled):active { transform: scale(.99); }
  .game:focus-visible { outline: 2px solid var(--ring); outline-offset: 2px; }
  .game:disabled { cursor: not-allowed; }
  .game:disabled:not([aria-busy="true"]) > * { opacity: .6; }
  .head { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; gap: .75rem; align-items: center; }
  .thumbnail {
    display: grid;
    place-items: center;
    width: 2.5rem;
    height: 2.5rem;
    border-radius: var(--radius-md);
    background: color-mix(in srgb, var(--tile) 20%, var(--card));
    color: var(--tile);
  }
  .name { font-weight: 700; }
  .details { display: flex; flex: 1; flex-direction: column; gap: .625rem; min-width: 0; }
  .description { flex: 1; color: var(--muted-foreground); font-size: var(--type-small); line-height: 1.45; }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: .25rem .875rem;
    padding-top: .5rem;
    border-top: 1px solid var(--border);
    color: var(--muted-foreground);
    font-size: var(--type-small);
  }
  .meta span { display: inline-flex; align-items: center; gap: .3rem; white-space: nowrap; }
  .go { color: var(--muted-foreground); transition: color .15s, transform .15s; }
  .game:disabled .go { visibility: hidden; }
  .game[aria-busy="true"] .go { visibility: visible; color: var(--tile); }
  .game:not(:disabled):hover .go { color: var(--tile); transform: translateX(2px); }
  .go :global(.spin) { animation: spin 1s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) {
    .game, .go { transition: none; }
    .go :global(.spin) { animation-duration: 3s; }
  }
</style>
