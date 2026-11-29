<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Button } from "#lib/components/ui/button/index.js";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import PasswordField from "#lib/components/fields/PasswordField.svelte";
  import { Input } from "#lib/components/ui/input/index.js";
  import { Fingerprint } from "@lucide/svelte";
  import { untrack } from "svelte";
  import { messageFrom } from "#lib/connection/client";
  import { defaultAccountProvider, HostedAccount } from "#lib/identity/hosted-account";
  import { preparePrivateKey } from "#lib/identity/local-identity";
  import { readAppearance } from "#lib/theme";
  import Modal from "./Modal.svelte";

  type AccountResult = Awaited<ReturnType<typeof HostedAccount.open>>;
  let { open, migration, onlocal, onlink, oncomplete }: {
    open: boolean;
    migration?: { username: string; origin?: string; submit: (provider: string, username: string, password: string) => Promise<AccountResult> };
    onlocal: () => Promise<void>;
    onlink?: () => void;
    oncomplete: (result: AccountResult) => void;
  } = $props();
  let provider = $state(defaultAccountProvider);
  let username = $state("");
  let password = $state("");
  let confirmation = $state("");
  let recoveryCode = $state("");
  let resetting = $state(false);
  let creating = $state(false);
  let importing = $state(false);
  let file = $state<File>();
  let passphrase = $state("");
  let busy = $state(false);
  let error = $state("");
  let registering = $derived(creating || Boolean(migration));

  untrack(() => {
    if (migration) {
      username = migration.username;
      if (migration.origin) provider = "";
    }
  });

  function toggleMode() {
    creating = !creating;
    password = "";
    error = "";
  }

  function toggleReset() {
    resetting = !resetting;
    password = "";
    confirmation = "";
    recoveryCode = "";
    error = "";
  }

  async function createPrivateKey() {
    if (importing && !file) throw new Error($_("identity.local.chooseBackup"));
    return preparePrivateKey(importing ? file : undefined, passphrase);
  }

  async function continueLocally() {
    busy = true;
    error = "";
    password = "";
    passphrase = "";
    try { await onlocal(); }
    catch (cause) { error = messageFrom(cause); }
    finally { busy = false; }
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    error = "";
    try {
      if (resetting && password !== confirmation) throw new Error($_("errors.passwordMismatch"));
      const result = resetting ? await HostedAccount.resetPassword(provider, username, recoveryCode, password)
        : migration ? await migration.submit(provider, username, password)
          : await HostedAccount.open(provider, username, password,
            creating ? { privateKey: createPrivateKey, servers: [], appearance: readAppearance() } : undefined);
      password = "";
      confirmation = "";
      recoveryCode = "";
      passphrase = "";
      file = undefined;
      oncomplete(result);
    } catch (cause) {
      error = messageFrom(cause);
    } finally {
      busy = false;
    }
  }
</script>

<Modal {open} title={migration ? (migration.origin ? $_("account.titleTransfer") : $_("account.titleConvert"))
    : resetting ? $_("account.resetPassword") : creating ? $_("account.titleCreate") : $_("account.titleSignIn")}
  description={migration ? $_("account.descriptionMigrate")
    : resetting ? $_("account.resetDescription") : $_("account.description")}
  dismissible={false}>
  {#snippet icon()}<Fingerprint size={22} />{/snippet}
  {#if error}<p class="form-error" role="alert">{error}</p>{/if}
  <form class="dialog-form" onsubmit={submit}>
    <label>{migration?.origin ? $_("account.newProvider") : $_("account.provider")}<Input required spellcheck="false" autocomplete="off" autocapitalize="off" inputmode="url"
      bind:value={provider} disabled={busy} placeholder={defaultAccountProvider} /></label>
    <label>{$_("identity.username")}<Input autocomplete="username" required spellcheck="false" autocapitalize="off" maxlength={32}
      bind:value={username} disabled={busy} /></label>
    {#if resetting}
      <PasswordField label={$_("account.recoveryCode")} required autocomplete="off" bind:value={recoveryCode} disabled={busy} />
    {/if}
    {#key registering || resetting}
      <PasswordField label={$_(resetting ? "account.newPassword" : "account.password")} required minlength={12} maxlength={256}
        autocomplete={registering || resetting ? "new-password" : "current-password"} bind:value={password} disabled={busy} />
    {/key}
    {#if resetting}
      <PasswordField label={$_("account.confirmNewPassword")} required minlength={12} maxlength={256}
        autocomplete="new-password" bind:value={confirmation} disabled={busy} />
    {:else if !registering}
      <Button variant="link" class="justify-self-start px-0" type="button" disabled={busy} onclick={toggleReset}>
        {$_("account.forgotPassword")}
      </Button>
    {/if}
    {#if creating}
      <Checkbox label={$_("identity.local.useBackup")} bind:checked={importing} disabled={busy} />
      {#if importing}
        <label>{$_("identity.local.backup")}<input type="file" accept=".identity" required disabled={busy}
          onchange={(event) => { file = event.currentTarget.files?.[0]; }} /></label>
        <label>{$_("identity.local.passphrase")}<Input type="password" required minlength={12} autocomplete="off" bind:value={passphrase} disabled={busy} /></label>
      {/if}
    {/if}
    <div class="dialog-actions">
      <Button variant="outline" type="button" disabled={busy} onclick={migration ? continueLocally : resetting ? toggleReset : toggleMode}>
        {migration ? $_("common.cancel") : creating || resetting ? $_("account.backToSignIn") : $_("account.createAccount")}
      </Button>
      <Button variant="default" type="submit" disabled={busy}>
        {migration?.origin ? (busy ? $_("account.transferring") : $_("account.transfer"))
          : resetting ? $_(busy ? "account.resetting" : "account.resetPassword")
          : registering ? (busy ? $_("account.creating") : $_("account.createAccount")) : (busy ? $_("account.signingIn") : $_("account.signIn"))}
      </Button>
    </div>
  </form>
  {#if !migration && !resetting}
    <div class="local-option">
      <Button variant="outline" class="w-full" type="button" disabled={busy} onclick={continueLocally}
        aria-describedby="local-identity-hint">{$_("account.continueLocal")}</Button>
      <p id="local-identity-hint" class="field-hint">{$_("account.localHint")}</p>
      {#if onlink}
        <Button variant="outline" class="w-full" type="button" disabled={busy} onclick={onlink}>{$_("deviceLink.import.title")}</Button>
      {/if}
    </div>
  {/if}
</Modal>

<style>
  .local-option {
    display: grid;
    gap: 0.5rem;
    margin-top: 1rem;
    padding-top: 1rem;
    border-top: 1px solid var(--border);
    text-align: center;
  }
</style>
