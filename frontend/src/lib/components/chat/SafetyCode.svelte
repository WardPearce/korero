<script lang="ts">
  import { liveQuery } from "dexie";
  import { openConversation, type OpenedConversation } from "#lib/chat/direct-archive";
  import type { ContactRoute, ContactSession } from "#lib/chat/contact-routes";
  import { pinSafetyCode } from "#lib/chat/safety-pins";
  import { preferences } from "#lib/preferences";
  import SafetyCodeDialog from "./SafetyCodeDialog.svelte";

  let { route, session, name }: { route: ContactRoute; session: ContactSession; name: string } = $props();
  let opened = $state.raw<OpenedConversation>();
  let verified = $state(false);

  // Route objects are replaced whenever the contact index changes, so the effect follows the address instead.
  const target = $derived(JSON.stringify([route.origin, route.serverId, route.ownerId, route.peerId, session.snapshot.connectionId]));

  $effect(() => {
    const [origin, serverId, ownerId, peerId, connectionId] = JSON.parse(target) as string[];
    const scope = { origin: origin!, serverId: serverId!, ownerId: ownerId!, connectionId: connectionId! };
    let current = true;
    opened = undefined;
    void (async () => {
      const conversation = await openConversation(scope, peerId!);
      if (!current) return;
      opened = conversation;
    })().catch(() => {});
    return () => { current = false; };
  });

  $effect(() => {
    const conversation = opened;
    verified = false;
    if (!conversation) return;
    const subscription = liveQuery(() => preferences.local.get(conversation.pinKey)).subscribe({
      next: (pinned) => { verified = pinned?.value === conversation.conversation.safetyCode; },
      error: () => { verified = false; },
    });
    return () => subscription.unsubscribe();
  });
</script>

{#if opened}
  {@const { pinKey, conversation } = opened}
  <SafetyCodeDialog code={conversation.safetyCode} {name} {verified}
    onverify={() => pinSafetyCode(pinKey, conversation.safetyCode)} />
{/if}
