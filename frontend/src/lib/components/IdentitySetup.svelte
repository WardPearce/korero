<script lang="ts" module>
  export type IdentitySetupStep = "hosted" | "local" | "link" | "transfer";
</script>

<script lang="ts">
  import AccountSetup from "#lib/components/AccountSetup.svelte";
  import DeviceLinkImport from "#lib/components/DeviceLinkImport.svelte";
  import LocalIdentitySetup from "#lib/components/LocalIdentitySetup.svelte";
  import type { HostedAccount } from "#lib/identity/hosted-account";
  import type { LocalProfile } from "#lib/identity/local-identity";

  type HostedSession = Awaited<ReturnType<typeof HostedAccount.open>>;

  /** The dialogs for choosing, creating, linking or moving the identity this device signs in with. */
  let { step = $bindable(), username, provider, transfer, oncontinuelocally, onhosted, onlocal }: {
    step: IdentitySetupStep | null;
    username: string;
    /** The current hosted account's provider, when moving it to another. */
    provider?: string;
    transfer: (provider: string, username: string, password: string) => Promise<HostedSession>;
    oncontinuelocally: () => Promise<void>;
    onhosted: (session: HostedSession) => void;
    onlocal: (profile: LocalProfile) => void;
  } = $props();
</script>

{#if step === "transfer"}
  <AccountSetup open={true} migration={{ username, origin: provider, submit: transfer }}
    onlocal={async () => { step = null; }} oncomplete={onhosted} />
{:else if step === "hosted"}
  <AccountSetup open={true} onlocal={oncontinuelocally} onlink={() => { step = "link"; }} oncomplete={onhosted} />
{:else if step === "local"}
  <LocalIdentitySetup open={true} onback={() => { step = "hosted"; }} oncomplete={onlocal} />
{:else if step === "link"}
  <DeviceLinkImport open={true} onback={() => { step = "hosted"; }}
    oncomplete={(linked) => linked.kind === "local" ? onlocal(linked.profile) : onhosted(linked.result)} />
{/if}
