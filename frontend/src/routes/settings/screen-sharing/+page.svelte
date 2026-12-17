<script lang="ts">
  import { MonitorUp } from "@lucide/svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import { _ } from "#lib/i18n";
  import { screenShareSettings } from "#lib/media/screen-share-settings.svelte";
</script>

<svelte:head><title>{$_("settings.screenSharing.pageTitle")}</title></svelte:head>

<main class="room-pane settings-pane">
  <header class="workspace-header">
    <div class="heading-icon"><MonitorUp size={19} aria-hidden="true" /></div>
    <h1>{$_("settings.screenSharing.title")}</h1>
  </header>
  <div class="workspace settings-content">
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
