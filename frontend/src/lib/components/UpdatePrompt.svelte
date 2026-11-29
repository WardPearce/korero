<script lang="ts">
  import { ArrowDownToLine } from "@lucide/svelte";
  import { onMount } from "svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { call, watchDesktopUpdates, type DesktopUpdateState } from "#lib/connection/platform";
  import { _ } from "#lib/i18n";

  let { deferred }: { deferred: boolean } = $props();
  let update = $state.raw<DesktopUpdateState>();
  let installing = $state(false);
  let requestError = $state(false);
  const status = $derived(update?.status);
  const busy = $derived(installing || status === "downloading" || status === "installing");

  onMount(() => watchDesktopUpdates((state) => { update = state; }));

  async function install() {
    installing = true;
    requestError = false;
    try {
      await call("update_install");
    } catch {
      requestError = true;
    } finally {
      installing = false;
    }
  }

  function dismiss() {
    if (update) update = { ...update, prompt: false };
    void call("update_dismiss_prompt").catch(() => {});
  }
</script>

<Modal bind:open={() => !deferred && update?.prompt === true, (open) => { if (!open) dismiss(); }}
  dismissible={!busy} title={$_("settings.update.promptTitle")}
  description={$_("settings.update.promptDescription", { version: update?.availableVersion })}>
  {#snippet icon()}<ArrowDownToLine size={20} aria-hidden="true" />{/snippet}
  {#if status === "downloading" || status === "installing"}
    <p class="field-hint" role="status">{$_(`settings.update.${status}`, { version: update?.availableVersion })}</p>
  {:else if status === "downloadFailed"}
    <p class="form-error" role="alert">{$_("settings.update.downloadFailed")}</p>
  {:else if requestError || status === "installFailed"}
    <p class="form-error" role="alert">{$_("settings.update.installFailed")}</p>
  {/if}
  <div class="dialog-actions">
    <Button variant="outline" disabled={busy} onclick={dismiss}>{$_("settings.update.later")}</Button>
    <Button disabled={busy} onclick={install}>{$_("settings.update.install")}</Button>
  </div>
</Modal>
