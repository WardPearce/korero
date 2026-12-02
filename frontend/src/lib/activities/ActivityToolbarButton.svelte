<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Gamepad2 } from "@lucide/svelte";
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { getActivities } from "./state.svelte";

  /** `compact` is the icon-only form used in the mobile voice controls. */
  let { compact = false }: { compact?: boolean } = $props();
  const activities = getActivities();
  const scope = $derived(activities.scope);
  const running = $derived(Boolean(activities.channelActivity));
  const joined = $derived(Boolean(activities.detail));
  // Without permission to start, the button still opens an activity someone else is running.
  const available = $derived(Boolean(scope && (running || scope.channel.canStartActivities)));
  const label = $derived(joined ? (activities.visible ? $_("activities.activities") : $_("activities.returnToGame"))
    : running ? $_("activities.open") : $_("activities.activities"));
  const tooltip = $derived(running && !joined ? $_("activities.activeHere") : label);
</script>

{#if available}
  <Tooltip text={tooltip}>{#snippet child({ props })}
    <Button {...props} variant={activities.visible ? "secondary" : "outline"} size={compact ? "icon" : "default"}
      class={["activities-button", { "icon-button": compact }]} aria-label={compact ? label : undefined} aria-pressed={activities.visible}
      onclick={() => activities.openFromToolbar()}>
      <Gamepad2 size={compact ? 18 : 15} aria-hidden="true" />
      {#if !compact}{label}{/if}
      {#if running}<span class="running-dot" aria-hidden="true"></span>{/if}
    </Button>
  {/snippet}</Tooltip>
{/if}

<style>
  :global(.activities-button) { position: relative; }
  .running-dot {
    position: absolute;
    top: 4px;
    inset-inline-end: 4px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--success);
    box-shadow: 0 0 0 2px var(--card);
  }
</style>
