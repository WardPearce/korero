<script lang="ts">
  import { _ } from "#lib/i18n";
  import { resolve } from "$app/paths";
  import { Settings2, Volume1, Volume2, VolumeX } from "@lucide/svelte";
  import Tooltip from "#lib/components/Tooltip.svelte";
  import * as Popover from "#lib/components/ui/popover/index.js";
  import { buttonVariants } from "#lib/components/ui/button/index.js";
  import { gameAudioPreferences as preferences } from "./audio/preferences.svelte";
  import GameVolumeFields from "./GameVolumeFields.svelte";

  const label = $derived(`${$_("activities.volume.label")}: ${preferences.muted ? $_("activities.volume.mute") : $_("activities.volume.value", { value: preferences.volume })}`);
</script>

<Popover.Root>
  <Tooltip text={label}>{#snippet child({ props })}
    <Popover.Trigger {...props} aria-label={label} class={[buttonVariants({ variant: "outline", size: "icon" }), "icon-button"]}>
      {#if preferences.muted || preferences.volume === 0}<VolumeX size={18} aria-hidden="true" />
      {:else if preferences.volume < 50}<Volume1 size={18} aria-hidden="true" />
      {:else}<Volume2 size={18} aria-hidden="true" />{/if}
    </Popover.Trigger>
  {/snippet}</Tooltip>
  <Popover.Content side="bottom" align="end" class="w-64 max-w-[calc(100vw-1.5rem)] grid gap-3" aria-label={$_("activities.volume.label")}>
    <GameVolumeFields />
    <a class="audio-settings-link" href={resolve("/settings/audio")}><Settings2 size={15} aria-hidden="true" /> {$_("activities.volume.settings")}</a>
  </Popover.Content>
</Popover.Root>
