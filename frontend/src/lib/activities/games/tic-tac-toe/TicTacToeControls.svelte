<script lang="ts">
  import { _ } from "#lib/i18n";
  import type { ActivityDetail } from "#lib/connection/client";
  import { ticTacToeTurn, type TicTacToeView } from "./status";

  let { detail, act, busy }: { detail: ActivityDetail; act: (action: unknown) => Promise<boolean>; busy: boolean } = $props();

  const view = $derived(detail.view as TicTacToeView | null);
  const name = (seat: number) => detail.players[seat]?.displayName ?? "";
  const canPlay = $derived(Boolean(view && detail.you.controlling && detail.you.seat !== null && ticTacToeTurn(view) === detail.you.seat));
  const markName = (mark: 0 | 1 | null) => mark === null ? $_("activities.ticTacToe.empty") : mark === 0 ? "X" : "O";
</script>

{#if view}
  <section class="game-side" aria-label={$_("activities.games.tic-tac-toe.name")}>
    <div class="score" aria-live="polite">
      <span class="side"><span class="mark x" aria-hidden="true">X</span>{name(0)}</span>
      <strong>{$_("activities.ticTacToe.score", { x: view.scores[0], o: view.scores[1] })}</strong>
      <span class="side"><span class="mark o" aria-hidden="true">O</span>{name(1)}</span>
    </div>
    {#if view.bestOf > 1}
      <p class="field-hint">{$_("activities.ticTacToe.round", { round: view.round, bestOf: view.bestOf })} · {$_("activities.ticTacToe.draws", { count: view.draws })}</p>
    {/if}
    {#if view.roundOver && !view.matchOver}
      <p role="status">{view.roundOver.winner === null ? $_("activities.ticTacToe.roundDrawn")
        : $_("activities.ticTacToe.roundWon", { name: name(view.roundOver.winner) })}</p>
    {/if}
    <!-- The same board as buttons, for keyboards and screen readers. -->
    <div class="sr-only" role="grid" aria-label={$_("activities.ticTacToe.grid")}>
      {#each [0, 1, 2] as row (row)}
        <div role="row">
          {#each [0, 1, 2] as column (column)}
            {@const cell = row * 3 + column}
            <button type="button" role="gridcell" disabled={!canPlay || busy || view.board[cell] !== null}
              aria-label={$_("activities.ticTacToe.cellMark", { row: row + 1, column: column + 1, mark: markName(view.board[cell] ?? null) })}
              onclick={() => act({ type: "place", cell })}></button>
          {/each}
        </div>
      {/each}
    </div>
  </section>
{/if}

<style>
  .score { display: flex; align-items: center; justify-content: space-between; gap: .75rem; font-size: var(--type-small); }
  .side { display: inline-flex; align-items: center; gap: .4rem; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mark { font-weight: 800; }
  .mark.x { color: var(--primary); }
  .mark.o { color: var(--accent); }
</style>
