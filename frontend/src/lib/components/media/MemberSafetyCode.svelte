<script lang="ts">
  import { liveQuery } from "dexie";
  import { untrack } from "svelte";
  import type { DeviceIdentity, Member } from "korero-chat/source";
  import { pinSafetyCode, safetyCodeFor, safetyPinKey } from "#lib/chat/safety-pins";
  import SafetyCodeDialog from "#lib/components/chat/SafetyCodeDialog.svelte";
  import { _ } from "#lib/i18n";
  import { preferences } from "#lib/preferences";

  let { serverId, ownId, identity, member, callKey, isCurrent }: {
    serverId: string;
    ownId: string;
    identity: DeviceIdentity;
    member: Member;
    callKey: string;
    isCurrent: (call: string, member: Member) => boolean;
  } = $props();

  const accountId = $derived(member.accountId);
  const publicKey = $derived(member.publicKey);
  let approval = $state.raw<{ code: string; pin: () => Promise<void> }>();
  let verified = $state(false);
  const pinKey = $derived(safetyPinKey(serverId, identity.publicKey, ownId, accountId));

  $effect(() => {
    const key = pinKey;
    const peer = { ...untrack(() => member), accountId, publicKey };
    const call = callKey;
    approval = undefined;
    verified = false;
    if (!peer.publicKey) return;
    let current = true;
    const candidate = safetyCodeFor(serverId, ownId, identity, { ...peer, publicKey: peer.publicKey }).catch(() => "");
    const subscription = liveQuery(() => preferences.local.get(key)).subscribe({
      next: async (pin) => {
        const expected = await candidate;
        if (!current) return;
        approval = expected ? {
          code: expected,
          pin: () => pinSafetyCode(key, expected, () => current && isCurrent(call, peer)),
        } : undefined;
        verified = Boolean(expected && pin?.value === expected);
      },
      error: () => { approval = undefined; verified = false; },
    });
    return () => {
      current = false;
      subscription.unsubscribe();
    };
  });

</script>

{#if !verified}
  <span class="text-muted-foreground">{$_("call.unverified")}</span>
{/if}
{#if approval}
  <SafetyCodeDialog code={approval.code} name={member.displayName} {verified} onverify={approval.pin} voice />
{/if}
