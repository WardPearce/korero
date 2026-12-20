<script lang="ts">
  import { _ } from "#lib/i18n";
  import ProfilePictureSettings from "#lib/components/ProfilePictureSettings.svelte";
  import ServerSessions from "#lib/components/ServerSessions.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import DeviceLinkExport from "#lib/components/DeviceLinkExport.svelte";
  import { ArrowDownLeft, LogOut, Smartphone, Trash2, UserRound } from "@lucide/svelte";
  import { apiFor, messageFrom, requestError } from "#lib/connection/client";
  import { downloadFile } from "#lib/download-file";
  import { exportIdentity } from "#lib/identity/identity";
  import { getWorkspace } from "#lib/workspace";

  const workspace = getWorkspace();
  const identity = $derived(workspace.identity);
  const providerHost = $derived(identity?.provider ? new URL(identity.provider).host : undefined);
  let passphrase = $state("");
  let backupBusy = $state(false);
  let backupStatus = $state("");
  let backupError = $state("");
  let linking = $state(false);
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
  let deleteProfileOpen = $state(false);
  let deleteProfileError = $state("");
  let deletingProfile = $state(false);
  let deleteAccountOpen = $state(false);
  let deleteAccountError = $state("");
  let deletingAccount = $state(false);
  let deleteAccountConfirm = $state("");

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

  async function exportKey(event: SubmitEvent) {
    event.preventDefault();
    if (backupBusy) return;
    backupBusy = true;
    backupStatus = "";
    backupError = "";
    try {
      const blob = await exportIdentity(passphrase);
      await downloadFile("korero.identity", new Blob([blob], { type: "text/plain" }));
      passphrase = "";
      backupStatus = $_("settings.identity.exported");
    } catch (error) {
      backupError = messageFrom(error);
    } finally {
      backupBusy = false;
    }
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

  function showDeleteProfile(open: boolean) {
    if (deletingProfile) return;
    deleteProfileOpen = open;
    deleteProfileError = "";
  }

  async function deleteProfile() {
    if (deletingProfile) return;
    deletingProfile = true;
    deleteProfileError = "";
    try {
      if (await workspace.deleteServerProfile()) deleteProfileOpen = false;
      else deleteProfileError = workspace.actionError;
    } finally {
      deletingProfile = false;
    }
  }

  function showDeleteAccount(open: boolean) {
    if (deletingAccount) return;
    deleteAccountOpen = open;
    deleteAccountError = "";
    deleteAccountConfirm = "";
  }

  async function deleteHostedAccount() {
    if (deletingAccount || deleteAccountConfirm.trim().toLowerCase() !== identity?.username) return;
    deletingAccount = true;
    deleteAccountError = "";
    try {
      if (await workspace.deleteHostedAccount()) deleteAccountOpen = false;
      else deleteAccountError = workspace.actionError;
    } finally {
      deletingAccount = false;
    }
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
    {#if identity}
      <section class="settings-card" aria-labelledby="identity-heading">
        <div class="settings-row">
          <div class="settings-heading">
            <h2 id="identity-heading">{identity.username}</h2>
            <p class="field-hint">{providerHost ? $_("settings.identity.hostedBy", { host: providerHost }) : $_("settings.identity.local")}</p>
          </div>
          <Button variant="outline" disabled={Boolean(workspace.pending)} onclick={signOut}>
            <LogOut size={16} aria-hidden="true" /> {$_("settings.account.signOut")}
          </Button>
        </div>
        <div class="identity-field">
          <h3>{$_("settings.identity.publicKey")}</h3>
          <div class="key-display"><code>{identity.publicKey}</code></div>
        </div>
        {#if signOutError}<p class="form-error" role="alert">{signOutError}</p>{/if}
      </section>

      <section class="settings-card" aria-labelledby="link-heading">
        <div class="settings-row">
          <div class="settings-heading">
            <h2 id="link-heading">{$_("settings.identity.linkPhone")}</h2>
            <p class="field-hint">
              {providerHost ? $_("settings.identity.linkHostedHint") : $_("settings.identity.linkLocalHint")}
              {$_("settings.identity.linkScanHint")}
            </p>
          </div>
          <Button onclick={() => { linking = true; }}>
            <Smartphone size={16} aria-hidden="true" /> {$_("settings.identity.showLinkCode")}
          </Button>
        </div>
      </section>

      <form class="settings-card dialog-form" aria-labelledby="backup-heading" onsubmit={exportKey}>
        <div class="settings-heading">
          <h2 id="backup-heading">{$_("settings.identity.backup")}</h2>
          <p class="field-hint" id="backup-hint">{$_("settings.identity.backupHint")}</p>
        </div>
        <div class="settings-form-row">
          <label>{$_("settings.identity.passphrase")}<Input type="password" autocomplete="off" required minlength={12} aria-describedby="backup-hint"
            bind:value={passphrase} disabled={backupBusy} /></label>
          <Button variant="outline" type="submit" disabled={backupBusy || passphrase.length < 12}>
            {backupBusy ? $_("settings.identity.exporting") : $_("settings.identity.export")}
          </Button>
        </div>
        {#if backupStatus}<p class="form-status" role="status">{backupStatus}</p>{/if}
        {#if backupError}<p class="form-error" role="alert">{backupError}</p>{/if}
      </form>

      <section class="settings-card" aria-labelledby="provider-heading">
        <div class="settings-row">
          <div class="settings-heading">
            <h2 id="provider-heading">{providerHost ? $_("account.provider") : $_("settings.account.hostedAccount")}</h2>
            <p class="field-hint">{providerHost ? $_("settings.identity.moveHint") : $_("settings.identity.convertHint")}</p>
          </div>
          <Button variant="outline" disabled={Boolean(workspace.pending)} onclick={workspace.showAccountSetup}>
            {providerHost ? $_("account.titleTransfer") : $_("account.titleConvert")}
          </Button>
        </div>
      </section>

      {#if linking}<DeviceLinkExport create={workspace.createDeviceLink} onclose={() => { linking = false; }} />{/if}
    {/if}
    {#if workspace.identity?.provider}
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
      <section class="settings-card" aria-labelledby="delete-account-heading">
        <div class="settings-row">
          <div class="settings-heading">
            <h2 id="delete-account-heading">{$_("settings.account.deleteHostedAccount")}</h2>
            <p class="field-hint">{$_("settings.account.deleteHostedAccountHint", { host: providerHost })}</p>
          </div>
          <Button variant="destructive" disabled={Boolean(workspace.pending)} onclick={() => showDeleteAccount(true)}>
            <Trash2 size={16} aria-hidden="true" /> {$_("settings.account.deleteHostedAccount")}
          </Button>
        </div>
      </section>
      {#if deleteAccountOpen}
        <Modal bind:open={() => deleteAccountOpen, showDeleteAccount} dismissible={!deletingAccount}
          title={$_("settings.account.deleteHostedAccountTitle")}
          description={$_("settings.account.deleteHostedAccountDescription", { host: providerHost })}>
          <form class="dialog-form" onsubmit={(event) => { event.preventDefault(); void deleteHostedAccount(); }}>
            <label>{$_("settings.account.deleteHostedAccountConfirm", { username: workspace.identity.username })}
              <Input autocomplete="off" autocapitalize="off" spellcheck={false} bind:value={deleteAccountConfirm} disabled={deletingAccount} />
            </label>
            {#if deleteAccountError}<p class="form-error" role="alert">{deleteAccountError}</p>{/if}
            <div class="dialog-actions">
              <Button variant="outline" disabled={deletingAccount} onclick={() => showDeleteAccount(false)}>{$_("common.cancel")}</Button>
              <Button type="submit" variant="destructive"
                disabled={deletingAccount || deleteAccountConfirm.trim().toLowerCase() !== workspace.identity.username}>
                {$_(deletingAccount ? "settings.account.deletingHostedAccount" : "settings.account.deleteHostedAccount")}
              </Button>
            </div>
          </form>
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
      <section class="settings-card" aria-labelledby="delete-profile-heading">
        <div class="settings-row">
          <div class="settings-heading">
            <h2 id="delete-profile-heading">{$_("settings.account.deleteProfile")}</h2>
            <p class="field-hint">{$_("settings.account.deleteProfileHint")}</p>
          </div>
          <Button variant="destructive" disabled={Boolean(workspace.pending)} onclick={() => showDeleteProfile(true)}>
            <Trash2 size={16} aria-hidden="true" /> {$_("settings.account.deleteProfile")}
          </Button>
        </div>
      </section>
      {#if deleteProfileOpen}
        <Modal bind:open={() => deleteProfileOpen, showDeleteProfile} dismissible={!deletingProfile}
          title={$_("settings.account.deleteProfileTitle", { server: workspace.serverTitle })}
          description={$_("settings.account.deleteProfileDescription")}>
          {#if deleteProfileError}<p class="form-error" role="alert">{deleteProfileError}</p>{/if}
          <div class="dialog-actions">
            <Button variant="outline" disabled={deletingProfile} onclick={() => showDeleteProfile(false)}>{$_("common.cancel")}</Button>
            <Button variant="destructive" disabled={deletingProfile} onclick={deleteProfile}>
              {$_(deletingProfile ? "settings.account.deletingProfile" : "settings.account.deleteProfile")}
            </Button>
          </div>
        </Modal>
      {/if}
    {:else}
      <p class="notice">{$_("settings.account.connectFirst")}</p>
    {/if}
  </div>
</main>

<style>
  .identity-field {
    display: grid;
    gap: 0.35rem;
  }

  .identity-field h3 {
    color: var(--muted-foreground);
    font-size: var(--type-small);
    font-weight: 500;
  }
</style>
