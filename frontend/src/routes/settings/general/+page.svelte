<script lang="ts">
  import { Settings } from "@lucide/svelte";
  import { onMount } from "svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import { desktopApp, getOpenAtLogin, setOpenAtLogin } from "#lib/connection/platform";

  let openAtLogin = $state(false);
  let ready = $state(false);
  let saving = $state(false);
  let status = $state("");
  let error = $state("");

  onMount(() => {
    if (!desktopApp()) return;
    void getOpenAtLogin().then((enabled) => {
      openAtLogin = enabled;
      ready = true;
    }).catch((cause: unknown) => {
      error = cause instanceof Error ? cause.message : "Could not read the start-on-boot setting.";
    });
  });

  async function toggleOpenAtLogin(enabled: boolean) {
    if (!ready || saving) return;
    saving = true;
    status = "";
    error = "";
    try {
      await setOpenAtLogin(enabled);
      openAtLogin = enabled;
      status = enabled ? "Korero.chat will start when you sign in." : "Korero.chat will no longer start when you sign in.";
    } catch (cause) {
      error = cause instanceof Error ? cause.message : "Could not update the start-on-boot setting.";
    } finally {
      saving = false;
    }
  }
</script>

<svelte:head><title>General · Korero.chat</title></svelte:head>

<main class="room-pane settings-pane">
  <header class="workspace-header"><div class="heading-icon"><Settings size={19} aria-hidden="true" /></div><h1>General</h1></header>
  <div class="workspace settings-content">
    {#if desktopApp()}
      <section class="settings-card" aria-labelledby="startup-heading">
        <div class="settings-heading">
          <h2 id="startup-heading">Startup</h2>
          <p class="field-hint">Launch Korero.chat automatically when you sign in to this computer.</p>
        </div>
        <Checkbox label="Start Korero.chat on boot" disabled={!ready || saving} bind:checked={() => openAtLogin, toggleOpenAtLogin} />
        {#if status}<p class="form-status" role="status">{status}</p>{/if}
        {#if error}<p class="form-error" role="alert">{error}</p>{/if}
      </section>
    {:else}
      <p class="notice">Start-on-boot is only available in the Korero.chat desktop app.</p>
    {/if}
  </div>
</main>
