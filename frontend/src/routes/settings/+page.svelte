<script lang="ts">
  import { _ } from "#lib/i18n";
  import ProfilePictureSettings from "#lib/components/ProfilePictureSettings.svelte";
  import ServerSessions from "#lib/components/ServerSessions.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import { ArrowDownLeft, LogOut, UserRound } from "@lucide/svelte";
  import { apiFor, messageFrom, requestError } from "#lib/connection/client";
  import { getWorkspace } from "#lib/workspace";

  const workspace = getWorkspace();
  let account = $derived(workspace.view.snapshot?.account);
  // Depend on the name string, not the account object: the snapshot is replaced on every
  // server update, which would otherwise reset the field while the user is typing.
  let serverDisplayName = $derived(account?.displayName ?? "");
  let accountName = $derived(serverDisplayName);
  let status = $state("");
  let profileError = $state("");
  let signOutError = $state("");
  let saving = $state(false);
  let recoveryOpen = $state(false);
  let recoveryBusy = $state(false);
  let recoveryCode = $state("");
  let recoveryError = $state("");
  let recoveryCopied = $state(false);

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!workspace.serverOrigin || saving || workspace.pending) return;
    saving = true;
    status = "";
    profileError = "";
    try {
      const result = await apiFor(workspace.serverOrigin).account.patch({ displayName: accountName.trim() });
      if (result.error) throw requestError(result.error);
      status = $_("settings.account.displayNameUpdated");
    } catch (error) {
      profileError = messageFrom(error);
    } finally {
      saving = false;
    }
  }

  async function disconnect() {
    status = "";
    profileError = "";
    if (!await workspace.disconnect()) profileError = workspace.actionError;
  }

  async function signOut() {
    signOutError = "";
    if (!await workspace.signOut()) signOutError = workspace.actionError;
  }

  async function createRecoveryCode() {
    if (recoveryBusy) return;
    recoveryBusy = true;
    recoveryError = "";
    try {
      recoveryCode = await workspace.createAccountRecoveryCode();
    } catch (error) {
      recoveryError = messageFrom(error);
    } finally {
      recoveryBusy = false;
    }
  }

  function showRecovery(open: boolean) {
    recoveryOpen = open;
    recoveryCode = "";
    recoveryError = "";
    recoveryCopied = false;
  }

  async function copyRecoveryCode() {
    try {
      await navigator.clipboard.writeText(recoveryCode);
      if (recoveryOpen) {
        recoveryCopied = true;
        recoveryError = "";
      }
    } catch {
      if (recoveryOpen) recoveryError = $_("settings.account.recoveryCopyFailed");
    }
  }
</script>

<svelte:head>
  <title>{$_("settings.account.pageTitle")}</title>
</svelte:head>

<main class="room-pane settings-pane">
  <header class="workspace-header">
    <div class="heading-icon"><UserRound size={19} aria-hidden="true" /></div>
    <h1>{$_("settings.account.title")}</h1>
  </header>
  <div class="workspace settings-content">
    {#if workspace.identity?.provider}
      <section class="settings-card" aria-labelledby="hosted-account-heading">
        <div class="settings-row">
          <div class="settings-heading">
            <h2 id="hosted-account-heading">{$_("settings.account.hostedAccount")}</h2>
            <p class="field-hint">{workspace.identity.username} · {new URL(workspace.identity.provider).host}</p>
          </div>
          <Button variant="outline" disabled={Boolean(workspace.pending)} onclick={signOut}>
            <LogOut size={16} aria-hidden="true" /> {$_("settings.account.signOut")}
          </Button>
        </div>
        {#if signOutError}<p class="form-error" role="alert">{signOutError}</p>{/if}
      </section>
      <section class="settings-card" aria-labelledby="recovery-heading">
        <div class="settings-row">
          <div class="settings-heading">
            <h2 id="recovery-heading">{$_("account.recoveryCode")}</h2>
            <p class="field-hint">{$_("settings.account.recoveryHint")}</p>
          </div>
          <Button variant="outline" onclick={() => showRecovery(true)}>{$_("settings.account.createRecoveryCode")}</Button>
        </div>
      </section>
      {#if recoveryOpen}
        <Modal bind:open={() => recoveryOpen, showRecovery} dismissible={!recoveryBusy}
          title={$_("account.recoveryCode")}
          description={$_(recoveryCode ? "settings.account.recoverySave" : "settings.account.recoveryReplace")}>
          {#if recoveryCode}
            <Input aria-label={$_("account.recoveryCode")} readonly value={recoveryCode}
              onclick={(event) => event.currentTarget.select()} class="font-mono" />
          {/if}
          {#if recoveryCopied}<p class="form-status" role="status">{$_("settings.account.recoveryCopied")}</p>{/if}
          {#if recoveryError}<p class="form-error" role="alert">{recoveryError}</p>{/if}
          <div class="dialog-actions">
            <Button variant="outline" disabled={recoveryBusy} onclick={() => showRecovery(false)}>
              {$_(recoveryCode ? "common.done" : "common.cancel")}
            </Button>
            {#if recoveryCode}
              <Button onclick={copyRecoveryCode}>{$_("settings.account.copyRecoveryCode")}</Button>
            {:else}
              <Button disabled={recoveryBusy} onclick={createRecoveryCode}>
                {$_(recoveryBusy ? "common.saving" : "settings.account.createRecoveryCode")}
              </Button>
            {/if}
          </div>
        </Modal>
      {/if}
    {/if}
    {#if account}
      <form class="dialog-form settings-card" aria-labelledby="server-profile-heading" onsubmit={save}>
        <div class="settings-row">
          <div class="settings-heading">
            <h2 id="server-profile-heading">{$_("settings.account.serverProfile")}</h2>
            <p class="field-hint">{workspace.serverTitle}</p>
          </div>
          <Button variant="outline" disabled={saving || Boolean(workspace.pending)} onclick={disconnect}>
            <ArrowDownLeft size={15} aria-hidden="true" /> {$_("settings.account.disconnect")}
          </Button>
        </div>
        <div class="settings-form-row">
          <label>{$_("settings.account.displayName")}<Input required maxlength={80} bind:value={accountName} /></label>
          <Button type="submit" disabled={saving || Boolean(workspace.pending) || !accountName.trim()}>{saving ? $_("common.saving") : $_("settings.account.saveName")}</Button>
        </div>
        {#if status}<p class="form-status" role="status">{status}</p>{/if}
        {#if profileError}<p class="form-error" role="alert">{profileError}</p>{/if}
      </form>
      {#if workspace.profilePictures}
        {#key workspace.view.snapshot?.connectionId}<ProfilePictureSettings {account} />{/key}
      {/if}
      {#key workspace.view.snapshot?.connectionId}
        <ServerSessions origin={workspace.serverOrigin} serverName={workspace.serverTitle} />
      {/key}
    {:else}
      <p class="notice">{$_("settings.account.connectFirst")}</p>
    {/if}
  </div>
</main>
