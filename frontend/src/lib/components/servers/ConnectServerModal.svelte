<script lang="ts">
  import { _ } from "#lib/i18n";
  import { ArrowRight, Cable, LockKeyhole } from "@lucide/svelte";
  import Checkbox from "#lib/components/fields/LabeledCheckbox.svelte";
  import PasswordField from "#lib/components/fields/PasswordField.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import { shortHost, type ServerInfo } from "#lib/connection/client";

  interface CertificateContact { origin: string; fingerprint: string; publiclyTrusted: boolean }
  interface Target { origin: string; info: ServerInfo }

  let {
    open = $bindable(false),
    connectBusy,
    connectVerifying = false,
    connectError,
    trustPrompt,
    discovery,
    accessPrompt,
    needsPassword,
    claimOwnership,
    invitationRequired,
    setupToken = $bindable(),
    serverPassword = $bindable(),
    serverCode = $bindable(),
    discoverAddress = $bindable(),
    remembered = $bindable(),
    onapprove,
    onsubmitcode,
    ondiscover,
    onreset,
    onbacktrust,
  }: {
    open?: boolean;
    connectBusy: boolean;
    /** Registration is solving the server's proof-of-work check, which can take a few seconds. */
    connectVerifying?: boolean;
    connectError: string;
    trustPrompt: (CertificateContact & { previous?: string }) | null;
    discovery: Target | null;
    accessPrompt: boolean;
    needsPassword: boolean;
    claimOwnership: boolean;
    invitationRequired: boolean;
    setupToken?: string;
    serverPassword?: string;
    serverCode?: string;
    discoverAddress?: string;
    remembered?: boolean;
    onapprove: () => void;
    onsubmitcode: (event: SubmitEvent) => void;
    ondiscover: (event: SubmitEvent) => void;
    onreset: () => void;
    onbacktrust: () => void;
  } = $props();

  const title = $derived(trustPrompt ? (trustPrompt.previous ? $_("connect.certificateChanged") : $_("connect.trustServer")) : discovery ? discovery.info.name : $_("connect.title"));
  const busyLabel = $derived(connectVerifying ? $_("connect.verifying") : $_("connect.connecting"));
  const description = $derived(discovery ? shortHost(discovery.origin) : $_("connect.description"));
</script>

<Modal bind:open {title} {description} dismissible={!connectBusy}>
  {#snippet icon()}{#if discovery?.info.passwordRequired}<LockKeyhole size={21} />{:else}<Cable size={21} />{/if}{/snippet}
  {#if connectError}<p class="form-error" role="alert">{connectError}</p>{/if}
  {#if trustPrompt}
    <div class="dialog-form">
      <p>{trustPrompt.origin}</p>
      <p>{$_("connect.compareFingerprint")}</p>
      {#if trustPrompt.previous}
        <div><small>{$_("connect.previousFingerprint")}</small><div class="key-display"><code>{trustPrompt.previous}</code></div></div>
      {/if}
      <div><small>{$_("connect.presentedFingerprint")}</small><div class="key-display"><code>{trustPrompt.fingerprint}</code></div></div>
      <div class="dialog-actions">
        <Button variant="outline" disabled={connectBusy} onclick={onbacktrust}>{$_("common.back")}</Button>
        <Button variant="default" disabled={connectBusy} onclick={onapprove}>{$_("connect.trustAndContinue")}</Button>
      </div>
    </div>
  {:else if discovery && accessPrompt}
    <form class="dialog-form" onsubmit={onsubmitcode}>
      {#if discovery.info.setupRequired || discovery.info.ownerRecovery}
        <label>{$_("connect.setupToken")}
          <Input type="password" autocomplete="off" spellcheck="false" bind:value={setupToken} />
        </label>
        <p class="field-hint">{$_("connect.setupTokenHint")}</p>
      {/if}
      {#if needsPassword}
        <PasswordField label={$_("connect.serverPassword")} autocomplete="current-password" required maxlength={128} bind:value={serverPassword} />
      {/if}
      {#if invitationRequired && !claimOwnership}
        <label>{$_("connect.invitationCode")}
          <Input type="password" required autocomplete="off" spellcheck="false" bind:value={serverCode} />
        </label>
      {/if}
      <div class="dialog-actions">
        <Button variant="outline" type="button" disabled={connectBusy} onclick={onreset}>{$_("common.back")}</Button>
        <Button type="submit" variant="default" disabled={connectBusy}>{connectBusy ? busyLabel : claimOwnership ? $_("connect.setUpServer") : $_("connect.connect")} <ArrowRight size={16} /></Button>
      </div>
    </form>
  {:else}
    <form class="dialog-form" onsubmit={ondiscover}>
      <label>{$_("connect.address")}<Input required autocomplete="off" inputmode="url" placeholder="example.com:8443" spellcheck="false" disabled={connectBusy} bind:value={discoverAddress} /></label>
      <Checkbox label={$_("connect.saveAddress")} bind:checked={remembered} />
      <Button variant="default" type="submit" disabled={connectBusy}>{connectBusy ? busyLabel : $_("connect.connect")} <ArrowRight size={16} /></Button>
    </form>
  {/if}
</Modal>
