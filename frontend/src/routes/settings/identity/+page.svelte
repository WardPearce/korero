<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import { Fingerprint, Smartphone } from "@lucide/svelte";
  import { messageFrom } from "#lib/connection/client";
  import { downloadFile } from "#lib/download-file";
  import { exportIdentity } from "#lib/identity/identity";
  import { getWorkspace } from "#lib/workspace";
  import DeviceLinkExport from "#lib/components/DeviceLinkExport.svelte";

  const workspace = getWorkspace();
  const identity = $derived(workspace.identity);
  const providerHost = $derived(identity?.provider ? new URL(identity.provider).host : undefined);
  let passphrase = $state("");
  let busy = $state(false);
  let status = $state("");
  let backupError = $state("");
  let linking = $state(false);

  async function exportKey(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    status = "";
    backupError = "";
    try {
      const blob = await exportIdentity(passphrase);
      await downloadFile("korero.identity", new Blob([blob], { type: "text/plain" }));
      passphrase = "";
      status = $_("settings.identity.exported");
    } catch (error) {
      backupError = messageFrom(error);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:head><title>{$_("settings.identity.pageTitle")}</title></svelte:head>
<main class="room-pane settings-pane">
  <header class="workspace-header"><div class="heading-icon"><Fingerprint size={19} aria-hidden="true" /></div><h1>{$_("settings.identity.title")}</h1></header>
  <div class="workspace settings-content">
    {#if identity}
      <section class="settings-card" aria-labelledby="identity-heading">
        <div class="settings-heading">
          <h2 id="identity-heading">{identity.username}</h2>
          <p class="field-hint">{providerHost ? $_("settings.identity.hostedBy", { host: providerHost }) : $_("settings.identity.local")}</p>
        </div>
        <div class="identity-field">
          <h3>{$_("settings.identity.publicKey")}</h3>
          <div class="key-display"><code>{identity.publicKey}</code></div>
        </div>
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
            bind:value={passphrase} disabled={busy} /></label>
          <Button variant="outline" type="submit" disabled={busy || passphrase.length < 12}>
            {busy ? $_("settings.identity.exporting") : $_("settings.identity.export")}
          </Button>
        </div>
        {#if status}<p class="form-status" role="status">{status}</p>{/if}
        {#if backupError}<p class="form-error" role="alert">{backupError}</p>{/if}
      </form>

      <section class="settings-card" aria-labelledby="provider-heading">
        <div class="settings-row">
          <div class="settings-heading">
            <h2 id="provider-heading">{providerHost ? $_("account.provider") : $_("settings.account.hostedAccount")}</h2>
            <p class="field-hint">
              {providerHost ? $_("settings.identity.moveHint")
                : $_("settings.identity.convertHint")}
            </p>
          </div>
          <Button variant="outline" disabled={Boolean(workspace.pending)} onclick={workspace.showAccountSetup}>
            {providerHost ? $_("account.titleTransfer") : $_("account.titleConvert")}
          </Button>
        </div>
      </section>

      {#if linking}<DeviceLinkExport create={workspace.createDeviceLink} onclose={() => { linking = false; }} />{/if}
    {:else}
      <p class="notice">{$_("settings.identity.signInFirst")}</p>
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
