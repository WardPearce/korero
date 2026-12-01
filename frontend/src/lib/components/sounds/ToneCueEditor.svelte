<script lang="ts">
  import { Play } from "@lucide/svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Textarea } from "#lib/components/ui/textarea/index.js";
  import { formatCue, parseCue, synthTypes, type Sound } from "#lib/custom-sounds";
  import { _ } from "#lib/i18n";
  import type { SoundPreferences } from "#lib/sound-preferences.svelte";
  import { defaultCue, previewCue } from "#lib/ui-sounds";

  let { sound, store }: { sound: Sound; store: SoundPreferences } = $props();

  const id = $props.id();
  const saved = $derived(store.customCues[sound]);
  // The editor starts from the saved cue, or the built-in one, and is not reset by later saves.
  // svelte-ignore state_referenced_locally
  let source = $state(saved ?? formatCue(defaultCue(sound)));
  let previewFailed = $state(false);
  let status = $state("");

  const parsed = $derived(parseCue(source));
  const error = $derived(parsed.ok ? undefined : $_(`settings.notifications.customSounds.errors.${parsed.error.key}`, parsed.error.values));
  const changed = $derived(source !== (saved ?? formatCue(defaultCue(sound))));

  function save() {
    if (!parsed.ok) return;
    store.saveCue(sound, source);
    status = $_("settings.notifications.customSounds.saved");
  }

  function reset() {
    store.removeCue(sound);
    source = formatCue(defaultCue(sound));
    previewFailed = false;
    status = $_("settings.notifications.customSounds.restored");
  }

  async function preview() {
    if (parsed.ok) previewFailed = !await previewCue(parsed.cue);
  }
</script>

<div class="editor">
  <div class="grid gap-1">
    <label for="{id}-source" class="text-sm font-medium">{$_("settings.notifications.customSounds.source")}</label>
    <Textarea id="{id}-source" class="source" spellcheck={false} autocomplete="off" aria-invalid={!parsed.ok}
      aria-describedby="{id}-format" bind:value={source} oninput={() => { status = ""; }} />
    <details id="{id}-format" class="field-hint">
      <summary>{$_("settings.notifications.customSounds.formatHeading")}</summary>
      <p>{$_("settings.notifications.customSounds.format", { synths: synthTypes.join(", ") })}</p>
    </details>
  </div>
  {#if error}<p class="form-error" role="alert">{error}</p>{/if}
  {#if previewFailed}<p class="form-error" role="alert">{$_("settings.notifications.customSounds.previewError")}</p>{/if}
  <div class="actions">
    <Button variant="outline" size="sm" disabled={!parsed.ok} onclick={preview}>
      <Play aria-hidden="true" /> {$_("settings.notifications.customSounds.preview")}
    </Button>
    <span class="flex-1"></span>
    <Button variant="outline" size="sm" disabled={!saved} onclick={reset}>{$_("settings.notifications.customSounds.reset")}</Button>
    <Button size="sm" disabled={!parsed.ok || !changed} onclick={save}>{$_("settings.notifications.customSounds.save")}</Button>
  </div>
  <p class="field-hint" role="status">{status}</p>
</div>

<style>
  .editor { display: grid; gap: .6rem; }
  .editor :global(.source) { min-height: 12rem; font-family: var(--font-mono, ui-monospace, monospace); font-size: var(--type-small); white-space: pre; }
  summary { cursor: pointer; width: fit-content; }
  details p { margin-top: .35rem; }
  .actions { display: flex; flex-wrap: wrap; gap: .5rem; }
</style>
