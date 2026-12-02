<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Button } from "#lib/components/ui/button/index.js";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import type { ActivityDetail } from "#lib/connection/client";
  import { clockRemaining, colourOf, formatClock, seatOf, type ChessView, type Colour } from "./status";

  let { detail, act, busy }: { detail: ActivityDetail; act: (action: unknown) => Promise<boolean>; busy: boolean } = $props();

  const view = $derived(detail.view as ChessView | null);
  const mine = $derived(view && detail.you.seat !== null ? colourOf(view, detail.you.seat) : null);
  const controlling = $derived(detail.you.controlling && detail.you.seat !== null && !view?.outcome);
  /** Server time minus local time when this state arrived, so clocks count down from the server's view. */
  const offset = $derived(detail.serverTime - Date.now());
  let now = $state(Date.now());
  const running = $derived(Boolean(view?.clock?.running));

  $effect(() => {
    if (!running) return;
    const timer = setInterval(() => { now = Date.now(); }, 200);
    return () => clearInterval(timer);
  });

  // Your side is listed at the bottom, as on the board.
  const order = $derived<Colour[]>(mine === "b" ? ["w", "b"] : ["b", "w"]);
  const name = (colour: Colour) => view ? detail.players[seatOf(view, colour)]?.displayName ?? "" : "";
  const sideName = (colour: Colour) => $_(colour === "w" ? "activities.chess.white" : "activities.chess.black");
  const moveRows = $derived.by(() => {
    const history = view?.history ?? [];
    const rows: { number: number; white: string; black?: string }[] = [];
    for (let index = 0; index < history.length; index += 2) rows.push({ number: index / 2 + 1, white: history[index]!, black: history[index + 1] });
    return rows;
  });
  const glyph: Record<string, string> = { p: "♟", n: "♞", b: "♝", r: "♜", q: "♛", k: "♚" };
  const moveKey = (move: ChessView["legalMoves"][number]) => `${move.from}${move.to}${move.promotion ?? ""}`;
  let chosenMove = $state("");
  const moveOptions = $derived((view?.legalMoves ?? []).map((move) => ({ value: moveKey(move), label: move.san })));
  const selectedMove = $derived(view?.legalMoves.find((move) => moveKey(move) === chosenMove));

  async function playChosen(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !controlling || !selectedMove) return;
    const { from, to, promotion } = selectedMove;
    if (await act({ type: "move", from, to, ...(promotion ? { promotion } : {}) })) chosenMove = "";
  }
</script>

{#if view}
  <section class="game-side" aria-label={$_("activities.games.chess.name")}>
    <ul class="clocks">
      {#each order as colour (colour)}
        {@const left = clockRemaining(view, colour, now + offset)}
        <li class={["clock-row", { active: view.turn === colour && !view.outcome }]}>
          <span class="swatch" data-colour={colour} aria-hidden="true"></span>
          <span class="who"><strong>{name(colour)}</strong> <span class="field-hint">{sideName(colour)}</span></span>
          {#if left !== null}
            <span class={["clock", { low: left < 10_000 }]} aria-label={$_("activities.chess.clock", { side: sideName(colour), time: formatClock(left) })}>
              {formatClock(left)}
            </span>
          {/if}
          {#if view.captured[colour].length}
            <span class="captured" aria-label={$_("activities.chess.captured") + ": " + view.captured[colour].map((piece) => $_(`activities.chess.pieces.${piece}`)).join(", ")}>
              {view.captured[colour].map((piece) => glyph[piece]).join("")}
            </span>
          {/if}
        </li>
      {/each}
    </ul>

    {#if view.check && !view.outcome}<p class="status" role="status">{$_("activities.chess.check")}</p>{/if}
    {#if view.drawOffer && mine && view.drawOffer !== mine && controlling}
      <div class="offer" role="status">
        <p>{$_("activities.chess.opponentOffersDraw")}</p>
        <div class="actions">
          <Button size="sm" disabled={busy} onclick={() => act({ type: "acceptDraw" })}>{$_("activities.chess.acceptDraw")}</Button>
          <Button size="sm" variant="outline" disabled={busy} onclick={() => act({ type: "declineDraw" })}>{$_("activities.chess.declineDraw")}</Button>
        </div>
      </div>
    {/if}

    {#if controlling}
      <div class="actions">
        <Button size="sm" variant="outline" disabled={busy || view.drawOffer === mine} onclick={() => act({ type: "offerDraw" })}>
          {view.drawOffer === mine ? $_("activities.chess.drawOffered") : $_("activities.chess.offerDraw")}
        </Button>
        {#if view.claimable.threefold || view.claimable.fiftyMove}
          <Button size="sm" variant="outline" disabled={busy} onclick={() => act({ type: "claimDraw" })}>{$_("activities.chess.claimDraw")}</Button>
        {/if}
        <Button size="sm" variant="outline" disabled={busy} onclick={() => act({ type: "resign" })}>{$_("activities.chess.resign")}</Button>
      </div>
      {#if moveOptions.length}
        <form class="keyboard-move" onsubmit={playChosen}>
          <SelectField label={$_("activities.chess.keyboardMove")} placeholder={$_("activities.chess.chooseMove")} options={moveOptions}
            bind:value={chosenMove} disabled={busy} />
          <Button size="sm" type="submit" disabled={busy || !selectedMove}>{$_("activities.chess.play")}</Button>
        </form>
      {/if}
    {/if}

    <h3 class="section-label">{$_("activities.chess.moves")}</h3>
    {#if moveRows.length}
      <ol class="moves">
        {#each moveRows as row (row.number)}
          <li><span class="number">{row.number}.</span><span>{row.white}</span><span>{row.black ?? ""}</span></li>
        {/each}
      </ol>
    {:else}
      <p class="field-hint">{$_("activities.chess.noMoves")}</p>
    {/if}
  </section>
{/if}

<style>
  .clocks { display: grid; gap: .375rem; margin: 0; padding: 0; list-style: none; }
  .clock-row {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: .25rem .5rem;
    padding: .375rem .5rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .clock-row.active { border-color: var(--primary); background: var(--control-selected); }
  .swatch { width: .75rem; height: .75rem; border: 1px solid var(--foreground); border-radius: 50%; }
  .swatch[data-colour="w"] { background: #f6f2e8; }
  .swatch[data-colour="b"] { background: #2b2e33; }
  .who { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--type-small); }
  .clock { font-variant-numeric: tabular-nums; font-weight: 700; }
  .clock.low { color: var(--destructive); }
  .captured { grid-column: 2 / -1; font-size: 1rem; letter-spacing: .05em; color: var(--muted-foreground); }
  .status { font-weight: 700; color: var(--destructive); }
  .offer { display: grid; gap: .375rem; padding: .5rem; border: 1px solid var(--accent); border-radius: var(--radius-md); }
  .actions { display: flex; flex-wrap: wrap; gap: .375rem; }
  .keyboard-move { display: grid; gap: .375rem; }
  .moves { display: grid; gap: 2px; max-height: 14rem; margin: 0; padding: 0; overflow: auto; list-style: none; font-size: var(--type-small); }
  .moves li { display: grid; grid-template-columns: 2.5rem 1fr 1fr; font-variant-numeric: tabular-nums; }
  .number { color: var(--muted-foreground); }
</style>
