<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Button } from "#lib/components/ui/button/index.js";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import type { ActivityDetail } from "#lib/connection/client";
  import { pointNumber, type BackgammonView, type Step } from "./status";

  let { detail, act, busy }: { detail: ActivityDetail; act: (action: unknown) => Promise<boolean>; busy: boolean } = $props();

  const view = $derived(detail.view as BackgammonView | null);
  const seat = $derived(detail.you.seat);
  const controlling = $derived(detail.you.controlling && seat !== null);
  const onTurn = $derived(Boolean(view && controlling && view.turn === seat));
  const name = (side: number) => detail.players[side]?.displayName ?? "";
  const side = $derived((seat ?? 0) as 0 | 1);
  const place = (value: number | "bar" | "off") => value === "bar" ? $_("activities.backgammon.bar") : value === "off" ? $_("activities.backgammon.off")
    : $_("activities.backgammon.point", { point: pointNumber(side, value) });
  const stepKey = (step: Step) => `${step.from}/${step.to}/${step.die}`;
  let chosenStep = $state("");
  const stepOptions = $derived((view?.legalSteps ?? []).map((step) => ({ value: stepKey(step),
    label: $_("activities.backgammon.stepLabel", { from: place(step.from), to: place(step.to), die: step.die }) })));
  const selectedStep = $derived(view?.legalSteps.find((step) => stepKey(step) === chosenStep));

  async function playChosen(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !onTurn || !selectedStep) return;
    const { from, to, die } = selectedStep;
    if (await act({ type: "move", from, to, die })) chosenStep = "";
  }
</script>

{#if view}
  <section class="game-side" aria-label={$_("activities.games.backgammon.name")}>
    <ul class="sides">
      {#each [0, 1] as entry (entry)}
        <li class={["side-row", { active: view.turn === entry && (view.phase === "roll" || view.phase === "move") }]}>
          <span class="swatch" data-side={entry} aria-hidden="true"></span>
          <strong class="truncate">{name(entry)}</strong>
          <span class="field-hint">{$_("activities.backgammon.pips", { count: view.pips[entry] })}</span>
          {#if view.matchLength > 1}<span class="points">{view.scores[entry]}</span>{/if}
        </li>
      {/each}
    </ul>
    <p class="field-hint">
      {#if view.matchLength > 1}{$_("activities.backgammon.match", { points: view.matchLength })} · {/if}
      {#if view.cubeEnabled}{view.cube.owner === null ? $_("activities.backgammon.cube", { value: view.cube.value })
        : $_("activities.backgammon.cubeOwner", { value: view.cube.value, name: name(view.cube.owner) })}{/if}
    </p>
    {#if view.crawford}<p class="field-hint">{$_("activities.backgammon.crawford")}</p>{/if}
    <p aria-live="polite">
      {view.dice ? $_("activities.backgammon.dice", { dice: view.dice.join(" · ") }) : $_("activities.backgammon.noDice")}
      {#if view.phase === "move" && view.remaining.length}<br />{$_("activities.backgammon.remaining", { dice: view.remaining.join(" · ") })}{/if}
    </p>
    {#if view.phase === "gameOver" && view.lastGame}
      <p role="status">{$_("activities.backgammon.gameWon", { name: name(view.lastGame.winner), points: view.lastGame.points,
        kind: $_(`activities.results.reason.${view.lastGame.kind}`) })} {$_("activities.backgammon.nextGame")}</p>
    {/if}

    {#if view.phase === "doubleOffered"}
      {#if controlling && seat !== view.turn}
        <div class="offer" role="status">
          <p>{$_("activities.backgammon.doubleOffered", { name: name(view.turn), value: view.cube.value * 2 })}</p>
          <div class="actions">
            <Button size="sm" disabled={busy} onclick={() => act({ type: "accept" })}>{$_("activities.backgammon.accept")}</Button>
            <Button size="sm" variant="outline" disabled={busy} onclick={() => act({ type: "refuse" })}>{$_("activities.backgammon.refuse")}</Button>
          </div>
        </div>
      {:else if onTurn}
        <p role="status">{$_("activities.backgammon.waitingForAnswer")}</p>
      {/if}
    {/if}

    {#if onTurn}
      <div class="actions">
        {#if view.phase === "roll"}
          <Button size="sm" disabled={busy} onclick={() => act({ type: "roll" })}>{$_("activities.backgammon.roll")}</Button>
          {#if view.canDouble}
            <Button size="sm" variant="outline" disabled={busy} onclick={() => act({ type: "double" })}>
              {$_("activities.backgammon.double", { value: view.cube.value * 2 })}
            </Button>
          {/if}
        {/if}
        {#if view.canUndo}<Button size="sm" variant="outline" disabled={busy} onclick={() => act({ type: "undo" })}>{$_("activities.backgammon.undo")}</Button>{/if}
        {#if view.canEndTurn}<Button size="sm" disabled={busy} onclick={() => act({ type: "endTurn" })}>{$_("activities.backgammon.endTurn")}</Button>{/if}
      </div>
      {#if stepOptions.length}
        <form class="keyboard-move" onsubmit={playChosen}>
          <SelectField label={$_("activities.backgammon.moveList")} options={stepOptions} bind:value={chosenStep} disabled={busy} />
          <Button size="sm" type="submit" disabled={busy || !selectedStep}>{$_("activities.chess.play")}</Button>
        </form>
      {/if}
    {/if}
    {#if controlling && view.phase !== "matchOver"}
      <Button size="sm" variant="outline" disabled={busy} onclick={() => act({ type: "resign" })}>{$_("activities.backgammon.resign")}</Button>
    {/if}
  </section>
{/if}

<style>
  .sides { display: grid; gap: .375rem; margin: 0; padding: 0; list-style: none; }
  .side-row {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto;
    align-items: center;
    gap: .5rem;
    padding: .375rem .5rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-size: var(--type-small);
  }
  .side-row.active { border-color: var(--primary); background: var(--control-selected); }
  .swatch { width: .75rem; height: .75rem; border: 1px solid var(--foreground); border-radius: 50%; }
  .swatch[data-side="0"] { background: #f3efe4; }
  .swatch[data-side="1"] { background: #30343a; }
  .points { font-weight: 700; font-variant-numeric: tabular-nums; }
  .offer { display: grid; gap: .375rem; padding: .5rem; border: 1px solid var(--accent); border-radius: var(--radius-md); }
  .actions { display: flex; flex-wrap: wrap; gap: .375rem; }
  .keyboard-move { display: grid; gap: .375rem; }
</style>
