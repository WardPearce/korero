<script lang="ts">
  import { _ } from "#lib/i18n";
  import SliderField from "#lib/components/fields/SliderField.svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import { gameAudioPreferences as preferences } from "./audio/preferences.svelte";
  import { gameVolumeRange } from "./audio/settings";
</script>

<!-- The one game volume control, shared by Audio settings and the activity header so both always agree. -->
<div class="grid gap-2">
  <SliderField label={$_("settings.audio.gameVolume")} min={gameVolumeRange.min} max={gameVolumeRange.max} unit="%"
    bind:value={() => preferences.volume, (value) => preferences.setVolume(value)} />
  <Checkbox label={$_("settings.audio.muteGames")} bind:checked={() => preferences.muted, (muted) => preferences.setMuted(muted)} />
</div>
