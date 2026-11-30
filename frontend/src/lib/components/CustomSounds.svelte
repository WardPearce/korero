<script lang="ts">
  import { Play } from "@lucide/svelte";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Textarea } from "#lib/components/ui/textarea/index.js";
  import { formatCue, parseCue, readCustomSounds, saveCustomSounds, sounds, synthTypes, type Sound } from "#lib/custom-sounds";
  import { _ } from "#lib/i18n";
  import { defaultCue, previewCue, setCustomSounds } from "#lib/ui-sounds";

  /** Labels live at `settings.notifications.customSounds.sounds.<sound>`. */
  const soundLabels: Record<Sound, string> = {
    message: "settings.notifications.customSounds.sounds.message",
    directMessage: "settings.notifications.customSounds.sounds.directMessage",
    mention: "settings.notifications.customSounds.sounds.mention",
    poke: "settings.notifications.customSounds.sounds.poke",
    connect: "settings.notifications.customSounds.sounds.connect",
    disconnect: "settings.notifications.customSounds.sounds.disconnect",
    channel: "settings.notifications.customSounds.sounds.channel",
    memberJoined: "settings.notifications.customSounds.sounds.memberJoined",
    memberLeft: "settings.notifications.customSounds.sounds.memberLeft",
    mute: "settings.notifications.customSounds.sounds.mute",
    unmute: "settings.notifications.customSounds.sounds.unmute",
    deafen: "settings.notifications.customSounds.sounds.deafen",
    undeafen: "settings.notifications.customSounds.sounds.undeafen",
    afk: "settings.notifications.customSounds.sounds.afk",
    back: "settings.notifications.customSounds.sounds.back",
    screenShareStart: "settings.notifications.customSounds.sounds.screenShareStart",
    screenShareStop: "settings.notifications.customSounds.sounds.screenShareStop",
    cameraStart: "settings.notifications.customSounds.sounds.cameraStart",
    cameraStop: "settings.notifications.customSounds.sounds.cameraStop",
  };

  let saved = $state(readCustomSounds());
  let sound = $state<Sound>("message");
  let source = $state("");
  let saveFailed = $state(false);
  let previewFailed = $state(false);
  let status = $state("");

  const options = $derived(sounds.map((value) => ({
    value,
    label: saved[value] ? $_("settings.notifications.customSounds.customised", { sound: $_(soundLabels[value]) }) : $_(soundLabels[value]),
  })));
  const parsed = $derived(parseCue(source));
  const error = $derived(parsed.ok ? undefined : $_(`settings.notifications.customSounds.errors.${parsed.error.key}`, parsed.error.values));
  const changed = $derived(source !== (saved[sound] ?? formatCue(defaultCue(sound))));

  function load(next: Sound) {
    sound = next;
    source = saved[next] ?? formatCue(defaultCue(next));
    status = "";
    previewFailed = false;
  }
  load("message");

  function store(next: Partial<Record<Sound, string>>) {
    saveFailed = !saveCustomSounds(next);
    saved = next;
    setCustomSounds(next);
  }

  function save() {
    if (!parsed.ok) return;
    store({ ...saved, [sound]: source });
    status = $_("settings.notifications.customSounds.saved");
  }

  function reset() {
    const { [sound]: _removed, ...rest } = saved;
    store(rest);
    load(sound);
    status = $_("settings.notifications.customSounds.restored");
  }

  async function preview() {
    if (parsed.ok) previewFailed = !await previewCue(parsed.cue);
  }
</script>

<section class="settings-card" aria-labelledby="custom-sounds-heading">
  <details>
    <summary class="settings-heading">
      <h2 id="custom-sounds-heading">{$_("settings.notifications.customSounds.title")}</h2>
      <p class="field-hint">{$_("settings.notifications.customSounds.hint")}</p>
    </summary>
    <div class="editor">
      <SelectField label={$_("settings.notifications.customSounds.sound")} {options} bind:value={() => sound, load} />
      <div class="grid gap-1">
        <label for="custom-sound-source" class="text-sm font-medium">{$_("settings.notifications.customSounds.source")}</label>
        <Textarea id="custom-sound-source" class="source" spellcheck={false} autocomplete="off" aria-invalid={!parsed.ok}
          aria-describedby="custom-sound-format" bind:value={source} oninput={() => { status = ""; }} />
        <p id="custom-sound-format" class="field-hint">
          {$_("settings.notifications.customSounds.format", { synths: synthTypes.join(", ") })}
        </p>
      </div>
      {#if error}<p class="form-error" role="alert">{error}</p>{/if}
      {#if previewFailed}<p class="form-error" role="alert">{$_("settings.notifications.customSounds.previewError")}</p>{/if}
      {#if saveFailed}<p class="form-error" role="alert">{$_("settings.notifications.customSounds.saveError")}</p>{/if}
      <div class="actions">
        <Button variant="outline" disabled={!parsed.ok} onclick={preview}><Play size={15} aria-hidden="true" /> {$_("settings.notifications.customSounds.preview")}</Button>
        <span class="flex-1"></span>
        <Button variant="outline" disabled={!saved[sound]} onclick={reset}>{$_("settings.notifications.customSounds.reset")}</Button>
        <Button disabled={!parsed.ok || !changed} onclick={save}>{$_("settings.notifications.customSounds.save")}</Button>
      </div>
      <p class="field-hint" role="status">{status}</p>
    </div>
  </details>
</section>

<style>
  summary { cursor: pointer; }
  summary h2 { display: inline; }
  .editor { display: grid; gap: .75rem; margin-top: .9rem; }
  .editor :global(.source) { min-height: 14rem; font-family: var(--font-mono, ui-monospace, monospace); font-size: var(--type-small); white-space: pre; }
  .actions { display: flex; flex-wrap: wrap; gap: .5rem; }
</style>
