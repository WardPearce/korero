<script lang="ts">
  import { MonitorUp } from "@lucide/svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import { _ } from "#lib/i18n";
  import { screenShareSettings } from "#lib/media/screen-share-settings.svelte";

  const codecs = $derived([
    { value: "h264", label: $_("settings.screenSharing.codecH264") },
    { value: "vp8", label: $_("settings.screenSharing.codecVp8") },
  ] as const);
</script>

<svelte:head><title>{$_("settings.screenSharing.pageTitle")}</title></svelte:head>

<main class="room-pane settings-pane">
  <header class="workspace-header">
    <div class="heading-icon"><MonitorUp size={19} aria-hidden="true" /></div>
    <h1>{$_("settings.screenSharing.title")}</h1>
  </header>
  <div class="workspace settings-content">
    <section class="settings-card" aria-labelledby="screen-video-heading">
      <div class="settings-heading">
        <h2 id="screen-video-heading">{$_("settings.screenSharing.videoHeading")}</h2>
        <p class="field-hint">{$_("settings.screenSharing.videoHint")}</p>
      </div>
      <div>
        <SelectField label={$_("settings.screenSharing.codec")} options={codecs}
          bind:value={() => screenShareSettings.value.codec, (codec) => screenShareSettings.update({ codec })} />
        <p class="field-hint">{$_("settings.screenSharing.codecHint")}</p>
      </div>
    </section>

    <section class="settings-card" aria-labelledby="screen-preview-heading">
      <div class="settings-heading">
        <h2 id="screen-preview-heading">{$_("settings.screenSharing.previewHeading")}</h2>
      </div>
      <div>
        <Checkbox label={$_("settings.screenSharing.hidePreview")}
          bind:checked={() => screenShareSettings.value.hidePreviewInBackground,
            (hidePreviewInBackground) => screenShareSettings.update({ hidePreviewInBackground })} />
        <p class="field-hint">{$_("settings.screenSharing.hidePreviewHint")}</p>
      </div>
    </section>

    {#if !screenShareSettings.saved}
      <p class="form-error" role="alert">{$_("settings.screenSharing.saveError")}</p>
    {/if}
  </div>
</main>
