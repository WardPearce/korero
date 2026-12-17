<script lang="ts">
  import { AudioLines, Play, Square } from "@lucide/svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import SliderField from "#lib/components/fields/SliderField.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Progress } from "#lib/components/ui/progress/index.js";
  import { _ } from "#lib/i18n";
  import { speech } from "#lib/speech/speech.svelte";
  import { speechVoices, speedRange, volumeRange, type SpeechVoice } from "#lib/speech/speech-settings";

  const off = $derived(!speech.on);
  const percent = $derived(Math.round(speech.progress * 100));
  const voices = $derived(speechVoices.map(({ id, name, accent }) => ({
    value: id,
    label: `${name} · ${$_(`settings.speech.accents.${accent}`)}`,
  })));

  function setVoice(voice: SpeechVoice) {
    speech.update({ voice });
  }

  function preview() {
    speech.stop();
    void speech.speak($_("settings.speech.previewPhrase"));
  }
</script>

<svelte:head><title>{$_("settings.speech.pageTitle")}</title></svelte:head>

<main class="room-pane settings-pane">
  <header class="workspace-header">
    <div class="heading-icon"><AudioLines size={19} aria-hidden="true" /></div>
    <h1>{$_("settings.speech.title")}</h1>
  </header>
  <div class="workspace settings-content">
    <section class="settings-card" aria-labelledby="speech-heading">
      <div class="settings-heading">
        <h2 id="speech-heading">{$_("settings.speech.heading")}</h2>
        <p class="field-hint">{$_("settings.speech.hint")}</p>
      </div>
      <div class="controls">
        {#if !speech.available}
          <p class="field-hint" role="status">{$_("settings.speech.unavailable")}</p>
        {/if}
        <Checkbox label={$_("settings.speech.enable")} disabled={!speech.available}
          bind:checked={() => speech.settings.enabled, (enabled) => speech.update({ enabled })} />
        <SelectField label={$_("settings.speech.voice")} options={voices} disabled={off}
          bind:value={() => speech.settings.voice, setVoice} />
        <SliderField label={$_("settings.speech.speed")} unit="×" min={speedRange.min} max={speedRange.max} step={0.05}
          disabled={off}
          bind:value={() => speech.settings.speed, (speed) => speech.update({ speed })} />
        <SliderField label={$_("settings.speech.volume")} unit="%" min={volumeRange.min} max={volumeRange.max}
          disabled={off}
          bind:value={() => speech.settings.volume, (volume) => speech.update({ volume })} />
        <div class="speech-actions">
          <Button variant="outline" disabled={off} onclick={preview}>
            <Play size={15} aria-hidden="true" /> {$_("settings.speech.preview")}
          </Button>
          {#if speech.speaking || speech.processing}
            <Button variant="ghost" onclick={() => speech.stop()}>
              <Square size={14} aria-hidden="true" /> {$_("settings.speech.stop")}
            </Button>
          {/if}
        </div>
        {#if speech.status === "loading" && speech.progress > 0 && speech.progress < 1}
          <div class="model-status" role="status">
            <p class="field-hint">{$_("settings.speech.downloading", { percent })}</p>
            <Progress value={percent} aria-label={$_("settings.speech.downloading", { percent })} />
          </div>
        {:else if speech.status === "loading"}
          <p class="field-hint" role="status">{$_("settings.speech.loading")}</p>
        {:else if speech.status === "ready"}
          <p class="field-hint" role="status">{$_("settings.speech.ready")}</p>
        {/if}
        {#if speech.processing}
          <p class="field-hint" role="status">{$_("settings.speech.processing")}</p>
        {/if}
        {#if speech.error}
          <p class="form-error" role="alert">{$_("settings.speech.error", { message: speech.error })}</p>
        {/if}
        {#if !speech.saved}
          <p class="form-error" role="alert">{$_("settings.speech.saveError")}</p>
        {/if}
      </div>
    </section>

    <section class="settings-card" aria-labelledby="speech-pokes-heading">
      <div class="settings-heading">
        <h2 id="speech-pokes-heading">{$_("settings.speech.pokesHeading")}</h2>
      </div>
      <Checkbox label={$_("settings.speech.readPokes")} disabled={off}
        bind:checked={() => speech.settings.readPokes, (readPokes) => speech.update({ readPokes })} />
      <p class="field-hint">{$_("settings.speech.readPokesHint")}</p>
    </section>
  </div>
</main>

<style>
  .controls { display: grid; gap: .8rem; }
  .speech-actions { display: flex; flex-wrap: wrap; gap: .5rem; }
  .model-status { display: grid; gap: .4rem; }
</style>
