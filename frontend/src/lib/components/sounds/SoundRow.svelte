<script lang="ts">
  import { resolve } from "$app/paths";
  import { FileMusic, Pencil, Play, RotateCcw, Upload, X } from "@lucide/svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import type { Sound } from "#lib/custom-sounds";
  import { _ } from "#lib/i18n";
  import type { SoundFileError, SoundPreferences } from "#lib/sound-preferences.svelte";
  import { fileLimits, maxSpeechPhraseLength, soundSources, type SoundSource } from "#lib/sound-settings";
  import { speech } from "#lib/speech/speech.svelte";
  import { previewSound } from "#lib/ui-sounds";
  import ToneCueEditor from "./ToneCueEditor.svelte";

  let { sound, store, label, enabled, onEnabledChange, disabled = false }: {
    sound: Sound;
    store: SoundPreferences;
    /** The on/off checkbox's label; defaults to the sound's name. */
    label?: string;
    /** Pokes, mentions and direct messages keep their on/off switch in their notification settings. */
    enabled?: boolean;
    onEnabledChange?: (enabled: boolean) => void;
    disabled?: boolean;
  } = $props();

  /** Labels live at `settings.notifications.soundSource.<source>`. */
  const sourceLabels: Record<SoundSource, string> = {
    speech: "settings.notifications.soundSource.speech",
    builtIn: "settings.notifications.soundSource.builtIn",
    tone: "settings.notifications.soundSource.tone",
    file: "settings.notifications.soundSource.file",
  };

  const name = $derived($_(`settings.notifications.customSounds.sounds.${sound}`));
  const on = $derived(enabled ?? store.enabled(sound));
  const source = $derived(store.source(sound));
  const fileName = $derived(store.fileNames[sound]);
  const defaultSpeechPhrase = $derived($_(`speech.events.${sound}`));
  const customSpeechPhrase = $derived(store.settings.speechPhrases[sound]);
  const speechPhrase = $derived(customSpeechPhrase ?? defaultSpeechPhrase);
  const options = $derived(soundSources.map((value) => ({ value, label: $_(sourceLabels[value]) })));

  let editing = $state(false);
  let busy = $state(false);
  let fileError = $state<SoundFileError>();
  let previewFailed = $state(false);
  let picker = $state<HTMLInputElement>();

  function setEnabled(next: boolean) {
    if (onEnabledChange) onEnabledChange(next);
    else store.setEnabled(sound, next);
  }

  function setSource(next: SoundSource) {
    store.setSource(sound, next);
    fileError = undefined;
    // A fresh custom cue opens straight into the editor; choosing a file opens the picker.
    editing = next === "tone" && !store.customCues[sound];
    if (next === "file" && !fileName) picker?.click();
  }

  async function chooseFile(event: Event & { currentTarget: HTMLInputElement }) {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    if (!file) return;
    busy = true;
    try {
      fileError = await store.saveFile(sound, file);
      if (!fileError) previewFailed = !await previewSound(sound);
    } finally {
      busy = false;
    }
  }

  async function preview() {
    previewFailed = !await previewSound(sound);
  }
</script>

<div class="sound-row" class:off={!on || disabled}>
  <div class="row-main">
    <Checkbox label={label ?? name} {disabled} bind:checked={() => on, setEnabled} />
    <div class="row-controls">
      <SelectField hideLabel label={$_("settings.notifications.soundSource.label", { sound: name })} {options}
        bind:value={() => source, setSource} />
      <Button variant="outline" size="icon" aria-label={$_("settings.notifications.soundSource.preview", { sound: name })}
        title={$_("settings.notifications.soundSource.preview", { sound: name })} onclick={preview}>
        <Play aria-hidden="true" />
      </Button>
    </div>
  </div>

  <input bind:this={picker} type="file" accept=".mp3,audio/mpeg" hidden onchange={chooseFile} />

  {#if source === "tone"}
    <div class="detail">
      <div class="detail-line">
        <p class="field-hint flex-1">
          {store.customCues[sound] ? $_("settings.notifications.soundSource.toneSaved") : $_("settings.notifications.soundSource.toneUnsaved")}
        </p>
        <Button variant="ghost" size="sm" aria-expanded={editing} onclick={() => { editing = !editing; }}>
          <Pencil aria-hidden="true" /> {editing ? $_("settings.notifications.soundSource.closeEditor") : $_("settings.notifications.soundSource.editCue")}
        </Button>
      </div>
      {#if editing}<ToneCueEditor {sound} {store} />{/if}
    </div>
  {:else if source === "file"}
    <div class="detail">
      <div class="detail-line">
        <p class="field-hint file-name flex-1">
          {#if fileName}
            <FileMusic size={14} aria-hidden="true" /> <span class="truncate">{fileName}</span>
          {:else}
            {$_("settings.notifications.soundFile.none")}
          {/if}
        </p>
        <Button variant="outline" size="sm" disabled={busy} onclick={() => picker?.click()}>
          <Upload aria-hidden="true" /> {fileName ? $_("settings.notifications.soundFile.replace") : $_("settings.notifications.soundFile.choose")}
        </Button>
        {#if fileName}
          <Button variant="ghost" size="sm" disabled={busy} onclick={() => store.removeFile(sound)}>
            <X aria-hidden="true" /> {$_("settings.notifications.soundFile.remove")}
          </Button>
        {/if}
      </div>
      <p class="field-hint">{$_("settings.notifications.soundFile.hint", { megabytes: fileLimits.bytes / 1024 / 1024, seconds: fileLimits.seconds })}</p>
      {#if fileError}
        <p class="form-error" role="alert">
          {$_(`settings.notifications.soundFile.errors.${fileError}`, { megabytes: fileLimits.bytes / 1024 / 1024, seconds: fileLimits.seconds })}
        </p>
      {/if}
    </div>
  {:else if source === "speech"}
    <div class="detail">
      {#if speech.settings.enabled}
        <div class="detail-line">
          <div class="min-w-0 flex-1">
            <Input aria-label={$_("settings.notifications.soundSource.speechTextLabel", { sound: name })}
              maxlength={maxSpeechPhraseLength}
              bind:value={() => speechPhrase, (phrase) => store.setSpeechPhrase(sound, phrase)} />
          </div>
          {#if customSpeechPhrase !== undefined}
            <Button variant="ghost" size="sm" onclick={() => store.resetSpeechPhrase(sound)}>
              <RotateCcw aria-hidden="true" /> {$_("settings.notifications.customSounds.reset")}
            </Button>
          {/if}
        </div>
        <p class="field-hint">{$_("settings.notifications.soundSource.speechTextHint", { max: maxSpeechPhraseLength })}</p>
      {:else}
        <!-- Without Kokoro the recorded line plays, so that is what is shown. -->
        <Input aria-label={$_("settings.notifications.soundSource.speechTextLabel", { sound: name })} readonly value={defaultSpeechPhrase} />
        <p class="field-hint">
          {$_("settings.notifications.soundSource.speechOffBefore")}
          <a class="underline" href={resolve("/settings/speech")}>{$_("settings.notifications.soundSource.speechOffLink")}</a>
          {$_("settings.notifications.soundSource.speechOffAfter")}
        </p>
      {/if}
    </div>
  {/if}
  {#if previewFailed}<p class="form-error" role="alert">{$_("settings.notifications.soundSource.previewError")}</p>{/if}
</div>

<style>
  .sound-row { display: grid; gap: .5rem; padding-block: .55rem; }
  .sound-row + :global(.sound-row) { border-top: 1px solid var(--border); }
  .row-main { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .5rem 1rem; }
  .row-controls { display: flex; align-items: center; gap: .4rem; flex: 0 1 16rem; min-width: 12rem; }
  .row-controls > :global(:first-child) { flex: 1; }
  .off .row-controls, .off .detail { opacity: .7; }
  .detail { display: grid; gap: .5rem; padding-inline-start: 1.6rem; }
  .detail-line { display: flex; flex-wrap: wrap; align-items: center; gap: .4rem; }
  .file-name { display: flex; align-items: center; gap: .35rem; min-width: 0; }
</style>
