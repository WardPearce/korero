<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { _ } from "#lib/i18n";
  import { resolve } from "$app/paths";
  import { ChevronDown, Settings2 } from "@lucide/svelte";
  import * as Popover from "#lib/components/ui/popover/index.js";
  import { buttonVariants } from "#lib/components/ui/button/index.js";
  import { untrack } from "svelte";
  import { getAudioSettings } from "#lib/media/audio.svelte";
  import AudioDeviceFields from "./AudioDeviceFields.svelte";

  let { direction }: { direction: "input" | "output" } = $props();
  const audio = getAudioSettings();
  let label = $derived($_(direction === "input" ? "audio.quick.microphone" : "audio.quick.playback"));
</script>

<span class="quick-audio">
  <Popover.Root>
    <Tooltip text={label}>{#snippet child({ props })}
      <Popover.Trigger {...props} aria-label={label}
        class={buttonVariants({ variant: "outline", size: "icon", class: "h-(--control-height) w-8 rounded-s-none" })}>
        <ChevronDown size={14} aria-hidden="true" />
      </Popover.Trigger>
    {/snippet}</Tooltip>
    <Popover.Content aria-label={label} align="start"
      class="w-64 max-w-[calc(100vw-1.5rem)] max-h-[min(24rem,var(--bits-popover-content-available-height))] overflow-auto"
      {@attach () => { void untrack(() => audio.refreshDevices()); }}>
      <AudioDeviceFields {direction} />
      {#if !audio.available}<p class="field-hint">{$_("common.desktopOnly")}</p>{/if}
      {#if audio.error || audio.deviceError}<p role="status" class="form-error">{audio.error || audio.deviceError}</p>{/if}
      <a class="audio-settings-link" href={resolve("/settings/audio")}><Settings2 size={15} aria-hidden="true" /> {$_("audio.quick.settingsLink")}</a>
    </Popover.Content>
  </Popover.Root>
</span>
