<script lang="ts">
  import { Settings } from "@lucide/svelte";
  import { onMount } from "svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import SelectField from "#lib/components/fields/SelectField.svelte";
  import { desktopApp, getOpenAtLogin, setOpenAtLogin } from "#lib/connection/platform";
  import { _, localePreference, locales, setLocalePreference, type LocaleCode, type LocalePreference } from "#lib/i18n";
  import { setTimeFormat, timeFormat, type TimeFormat } from "#lib/time-format";
  import { defaultScreenFullscreen, getScreenFullscreen, saveScreenFullscreen, type ScreenFullscreenMode } from "#lib/preferences";

  let openAtLogin = $state(false);
  let ready = $state(false);
  let saving = $state(false);
  let status = $state("");
  let error = $state("");
  let languageError = $state("");
  let timeFormatError = $state("");
  let screenFullscreen = $state<ScreenFullscreenMode>(defaultScreenFullscreen);
  let screenFullscreenStatus = $state("");
  let screenFullscreenError = $state("");

  const screenFullscreenOptions = $derived([
    { value: "screen" as ScreenFullscreenMode, label: $_("settings.general.screenFullscreenScreen") },
    { value: "window" as ScreenFullscreenMode, label: $_("settings.general.screenFullscreenWindow") },
  ]);

  const timeFormatOptions = $derived([
    { value: "system" as TimeFormat, label: $_("settings.general.timeFormatSystem") },
    { value: "12h" as TimeFormat, label: $_("settings.general.timeFormat12") },
    { value: "24h" as TimeFormat, label: $_("settings.general.timeFormat24") },
  ]);

  const languageOptions = $derived([
    { value: "system" as LocalePreference, label: $_("settings.general.systemLanguage") },
    ...(Object.entries(locales) as [LocaleCode, { name: string }][]).map(([value, { name }]) => ({ value, label: name })),
  ]);

  onMount(() => {
    void getScreenFullscreen().then((mode) => { screenFullscreen = mode; }).catch(() => {});
    if (!desktopApp()) return;
    void getOpenAtLogin().then((enabled) => {
      openAtLogin = enabled;
      ready = true;
    }).catch((cause: unknown) => {
      error = cause instanceof Error ? cause.message : $_("settings.general.startupReadError");
    });
  });

  async function changeLanguage(preference: LocalePreference) {
    languageError = "";
    try {
      await setLocalePreference(preference);
    } catch (cause) {
      languageError = cause instanceof Error ? cause.message : $_("settings.general.languageError");
    }
  }

  function changeTimeFormat(format: TimeFormat) {
    timeFormatError = setTimeFormat(format) ? "" : $_("settings.general.timeFormatError");
  }

  async function changeScreenFullscreen(mode: ScreenFullscreenMode) {
    const previous = screenFullscreen;
    screenFullscreen = mode;
    screenFullscreenStatus = "";
    screenFullscreenError = "";
    try {
      await saveScreenFullscreen(mode);
      screenFullscreenStatus = $_("settings.general.screenFullscreenSaved");
    } catch {
      screenFullscreen = previous;
      screenFullscreenError = $_("settings.general.screenFullscreenError");
    }
  }

  async function toggleOpenAtLogin(enabled: boolean) {
    if (!ready || saving) return;
    saving = true;
    status = "";
    error = "";
    try {
      await setOpenAtLogin(enabled);
      openAtLogin = enabled;
      status = enabled ? $_("settings.general.startupEnabled") : $_("settings.general.startupDisabled");
    } catch (cause) {
      error = cause instanceof Error ? cause.message : $_("settings.general.startupUpdateError");
    } finally {
      saving = false;
    }
  }
</script>

<svelte:head><title>{$_("settings.general.pageTitle")}</title></svelte:head>

<main class="room-pane settings-pane">
  <header class="workspace-header"><div class="heading-icon"><Settings size={19} aria-hidden="true" /></div><h1>{$_("settings.general.title")}</h1></header>
  <div class="workspace settings-content">
    <section class="settings-card" aria-labelledby="language-heading">
      <div class="settings-heading">
        <h2 id="language-heading">{$_("settings.general.languageHeading")}</h2>
        <p class="field-hint">{$_("settings.general.languageHint")}</p>
      </div>
      <SelectField label={$_("settings.general.languageLabel")} options={languageOptions}
        bind:value={() => $localePreference, changeLanguage} />
      {#if languageError}<p class="form-error" role="alert">{languageError}</p>{/if}
    </section>
    <section class="settings-card" aria-labelledby="time-format-heading">
      <div class="settings-heading">
        <h2 id="time-format-heading">{$_("settings.general.timeFormatHeading")}</h2>
        <p class="field-hint">{$_("settings.general.timeFormatHint")}</p>
      </div>
      <SelectField label={$_("settings.general.timeFormatLabel")} options={timeFormatOptions}
        bind:value={() => $timeFormat, changeTimeFormat} />
      {#if timeFormatError}<p class="form-error" role="alert">{timeFormatError}</p>{/if}
    </section>
    <section class="settings-card" aria-labelledby="screen-fullscreen-heading">
      <div class="settings-heading">
        <h2 id="screen-fullscreen-heading">{$_("settings.general.screenFullscreenHeading")}</h2>
        <p class="field-hint">{$_("settings.general.screenFullscreenHint")}</p>
      </div>
      <SelectField label={$_("settings.general.screenFullscreenLabel")} options={screenFullscreenOptions}
        bind:value={() => screenFullscreen, changeScreenFullscreen} />
      {#if screenFullscreenStatus}<p class="form-status" role="status">{screenFullscreenStatus}</p>{/if}
      {#if screenFullscreenError}<p class="form-error" role="alert">{screenFullscreenError}</p>{/if}
    </section>
    {#if desktopApp()}
      <section class="settings-card" aria-labelledby="startup-heading">
        <div class="settings-heading">
          <h2 id="startup-heading">{$_("settings.general.startupHeading")}</h2>
          <p class="field-hint">{$_("settings.general.startupHint")}</p>
        </div>
        <Checkbox label={$_("settings.general.startOnBoot")} disabled={!ready || saving} bind:checked={() => openAtLogin, toggleOpenAtLogin} />
        {#if status}<p class="form-status" role="status">{status}</p>{/if}
        {#if error}<p class="form-error" role="alert">{error}</p>{/if}
      </section>
    {:else}
      <p class="notice">{$_("settings.general.startupDesktopOnly")}</p>
    {/if}
  </div>
</main>
