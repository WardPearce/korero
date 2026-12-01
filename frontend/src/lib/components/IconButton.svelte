<script lang="ts">
  import { Button } from "#lib/components/ui/button/index.js";
  import type { Snippet } from "svelte";
  import Tooltip from "./Tooltip.svelte";

  let {
    label,
    children,
    onclick,
    disabled = false,
    active,
    tooltip = true,
    class: classes = "",
  }: {
    label: string;
    children: Snippet;
    onclick?: () => void;
    disabled?: boolean;
    active?: boolean;
    /** Set false when a wrapper already shows the label, e.g. to explain a disabled button. */
    tooltip?: boolean;
    class?: string;
  } = $props();
</script>

<Tooltip text={tooltip ? label : undefined}>
  {#snippet child({ props })}
    <Button {...props} variant="outline" size="icon" type="button" aria-label={label} aria-pressed={active} {onclick} {disabled} class="icon-button {classes}">
      {@render children()}
    </Button>
  {/snippet}
</Tooltip>
