<script lang="ts">
  import { ArrowDownToLine } from "@lucide/svelte";
  import { onMount } from "svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { call, desktopApp, watchDesktopUpdates, type DesktopUpdateState } from "#lib/connection/platform";
  import { _ } from "#lib/i18n";

  const desktop = desktopApp();
  let update = $state.raw<DesktopUpdateState>();
  let pending = $state(false);
  let requestError = $state("");
  const status = $derived(update?.status ?? "idle");
  const busy = $derived(["checking", "downloading", "installing"].includes(status));
  const canInstall = $derived(["available", "ready", "downloadFailed", "installFailed"].includes(status));

  onMount(() => watchDesktopUpdates((state) => { update = state; }, () => { requestError = "readError"; }));

  async function run(command: string, error: string, args?: Record<string, unknown>) {
    pending = true;
    requestError = "";
    try {
      await call(command, args);
    } catch {
      requestError = error;
    } finally {
      pending = false;
    }
  }
</script>

<svelte:head><title>{$_("settings.update.pageTitle")}</title></svelte:head>

<main class="room-pane settings-pane">
  <header class="workspace-header"><div class="heading-icon"><ArrowDownToLine size={19} aria-hidden="true" /></div><h1>{$_("settings.update.title")}</h1></header>
  <div class="workspace settings-content">
    <section class="settings-card" aria-label={$_("settings.update.title")}>
      {#if update}
        <p class="field-hint">{$_("settings.update.version", { version: update.version })}</p>
      {/if}
      {#if update?.supported}
        <div>
          <Checkbox label={$_("settings.update.automatic")} disabled={pending || status === "installing"}
            bind:checked={() => update?.automatic ?? false, (enabled) => run("update_set_automatic", "saveError", { enabled })} />
          <p class="field-hint">{$_("settings.update.automaticHint")}</p>
        </div>
        <div class="flex flex-wrap gap-2">
          <Button variant="outline" disabled={pending || busy || status === "ready" || status === "installFailed"}
            onclick={() => run("update_check", "checkFailed")}>{$_("settings.update.check")}</Button>
          {#if canInstall}
            <Button disabled={pending} onclick={() => run("update_install", "installFailed")}>{$_("settings.update.install")}</Button>
          {/if}
        </div>
        {#if status.endsWith("Failed")}
          <p class="form-error" role="alert">{$_(`settings.update.${status}`)}</p>
        {:else if status !== "idle"}
          <p class="field-hint" role="status">{$_(`settings.update.${status}`, { version: update.availableVersion })}</p>
        {/if}
      {:else if !desktop || update}
        <p class="field-hint">{$_("settings.update.unavailable")}</p>
      {:else if !requestError}
        <p class="field-hint" role="status">{$_("settings.update.loading")}</p>
      {/if}
      {#if requestError}<p class="form-error" role="alert">{$_(`settings.update.${requestError}`)}</p>{/if}
    </section>
  </div>
</main>
