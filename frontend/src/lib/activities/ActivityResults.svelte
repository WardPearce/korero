<script lang="ts">
  import { _ } from "#lib/i18n";
  import { RotateCcw, Trophy } from "@lucide/svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import type { ActivityDetail } from "#lib/connection/client";
  import { resultReason } from "./labels";
  import { getActivities } from "./state.svelte";

  let { detail }: { detail: ActivityDetail } = $props();
  const activities = getActivities();
  const result = $derived(detail.result);
  const winners = $derived(result?.winners.map((seat) => detail.players[seat]?.displayName ?? "").filter(Boolean) ?? []);
  const youWon = $derived(detail.you.seat !== null && Boolean(result?.winners.includes(detail.you.seat)));
</script>

{#if result}
  <section class="results" role="status" aria-live="polite">
    <Trophy size={22} aria-hidden="true" class={youWon ? "text-(--success)" : "text-(--muted-foreground)"} />
    <div class="flex-content">
      <h3>{$_("activities.results.title")}{#if result.draw}: {$_("activities.results.draw")}
        {:else if youWon}: {$_("activities.results.youWon")}
        {:else if winners.length}: {$_("activities.results.won", { name: winners.join(", ") })}{/if}</h3>
      <p class="field-hint">{resultReason(result.reason)}{#if result.scores} · {$_("activities.results.scores")} {result.scores.join(" – ")}{/if}</p>
    </div>
    {#if detail.permissions.rematch}
      <Button disabled={Boolean(activities.busy)} onclick={() => void activities.rematch()}>
        <RotateCcw size={16} aria-hidden="true" /> {$_("activities.results.rematch")}
      </Button>
    {/if}
  </section>
{/if}

<style>
  .results {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: .75rem;
    padding: .75rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--card);
  }
  h3 { font-weight: 700; }
</style>
