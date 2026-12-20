<script lang="ts">
  import { onMount } from "svelte";
  import type { AccountSession } from "korero-chat/source";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { apiFor, messageFrom, requestError } from "#lib/connection/client";
  import { _, locale } from "#lib/i18n";
  import { timeOptions } from "#lib/time-format";

  let { origin, serverName }: { origin: string; serverName: string } = $props();
  let sessions = $state.raw<AccountSession[]>([]);
  let loading = $state(true);
  let loadError = $state("");
  let target = $state.raw<AccountSession | null>(null);
  let revoking = $state(false);
  let revokeError = $state("");
  let revoked = $state(false);
  const dateTime = $derived(new Intl.DateTimeFormat($locale, { dateStyle: "medium", timeStyle: "medium", ...$timeOptions }));

  async function load() {
    loading = true;
    loadError = "";
    revoked = false;
    try {
      const result = await apiFor(origin).account.sessions.get();
      if (result.error) throw requestError(result.error);
      sessions = result.data.sort((a, b) => Number(b.current === true) - Number(a.current === true) || b.lastActive - a.lastActive);
    } catch (error) {
      loadError = messageFrom(error);
    } finally {
      loading = false;
    }
  }

  function choose(session: AccountSession | null) {
    target = session;
    revoked = false;
    revokeError = "";
  }

  async function revoke() {
    if (!target || revoking) return;
    const { id } = target;
    revoking = true;
    revokeError = "";
    try {
      const result = await apiFor(origin).account.sessions({ id }).delete();
      if (result.error) throw requestError(result.error);
      sessions = sessions.filter((session) => session.id !== id);
      target = null;
      revoked = true;
    } catch (error) {
      revokeError = messageFrom(error);
    } finally {
      revoking = false;
    }
  }

  onMount(() => { void load(); });
</script>

<section class="settings-card" aria-labelledby="server-sessions-heading">
  <div class="settings-row">
    <div class="settings-heading">
      <h2 id="server-sessions-heading">{$_("settings.account.sessions.title")}</h2>
      <p class="field-hint">{serverName}</p>
    </div>
    <Button variant="outline" disabled={loading || Boolean(target)} onclick={load}>{$_("common.refresh")}</Button>
  </div>

  {#if loading}
    <p class="form-status" role="status">{$_("settings.account.sessions.loading")}</p>
  {:else if loadError}
    <p class="form-error" role="alert">{loadError}</p>
  {:else if !sessions.length}
    <p class="field-hint">{$_("settings.account.sessions.empty")}</p>
  {:else}
    <ul class="session-list" role="list">
      {#each sessions as session (session.id)}
        <li class="settings-row">
          <div class="settings-heading">
            <div class="session-name">
              <strong>{session.deviceName}</strong>
              {#if session.current}<span class="field-hint">{$_("settings.account.sessions.current")}</span>{/if}
            </div>
            <p class="field-hint">{$_("settings.account.sessions.lastActive", { date: dateTime.format(session.lastActive) })}</p>
            <p class="field-hint">{$_("settings.account.sessions.started", { date: dateTime.format(session.createdAt) })}</p>
          </div>
          <Button variant="outline"
            aria-label={$_("settings.account.sessions.revokeLabel", { device: session.deviceName, date: dateTime.format(session.createdAt) })}
            onclick={() => choose(session)}>{$_("settings.account.sessions.revoke")}</Button>
        </li>
      {/each}
    </ul>
  {/if}

  {#if revoked}<p class="form-status" role="status">{$_("settings.account.sessions.revoked")}</p>{/if}
</section>

{#if target}
  <Modal bind:open={() => target !== null, (open) => { if (!open) choose(null); }}
    dismissible={!revoking} title={$_("settings.account.sessions.confirmTitle")}
    description={target.current
      ? $_("settings.account.sessions.confirmCurrent", { server: serverName })
      : $_("settings.account.sessions.confirm", { device: target.deviceName, date: dateTime.format(target.createdAt), server: serverName })}>
    {#if revokeError}<p class="form-error" role="alert">{revokeError}</p>{/if}
    <div class="dialog-actions">
      <Button variant="outline" disabled={revoking} onclick={() => choose(null)}>{$_("common.cancel")}</Button>
      <Button variant="destructive" disabled={revoking} onclick={revoke}>
        {$_(revoking ? "settings.account.sessions.revoking" : "settings.account.sessions.revoke")}
      </Button>
    </div>
  </Modal>
{/if}

<style>
  .session-list { display: grid; gap: .75rem; max-height: 24rem; overflow-y: auto; overscroll-behavior: contain; padding-right: .25rem; }
  .session-list li { border-top: 1px solid var(--border); padding-top: .75rem; }
  .session-name { display: flex; flex-wrap: wrap; align-items: baseline; gap: .25rem .75rem; }
</style>
