<script lang="ts">
  import { LockKeyhole, ShieldCheck } from "@lucide/svelte";
  import IconButton from "#lib/components/IconButton.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import { messageFrom } from "#lib/connection/client";
  import { openConversation } from "#lib/chat/direct-archive";
  import type { ContactRoute, ContactSession } from "#lib/chat/contact-routes";
  import { preferences } from "#lib/preferences";
  import { _, t } from "#lib/i18n";

  /** Compares and pins the safety code of one route, which is specific to that server. */
  let { route, session, name }: { route: ContactRoute; session: ContactSession; name: string } = $props();
  let code = $state("");
  let pinKey = "";
  let verified = $state(false);
  let open = $state(false);
  let confirmation = $state("");
  let error = $state("");
  let pending = $state(false);
  // Route objects are replaced whenever the contact index changes, so the effect follows the address instead.
  const target = $derived(JSON.stringify([route.origin, route.serverId, route.ownerId, route.peerId, session.snapshot.connectionId]));
  const grouped = $derived(code.match(/.{4}/g)?.join(" ") ?? "");

  $effect(() => {
    const [origin, serverId, ownerId, peerId, connectionId] = JSON.parse(target) as string[];
    const scope = { origin: origin!, serverId: serverId!, ownerId: ownerId!, connectionId: connectionId! };
    let current = true;
    code = "";
    void (async () => {
      const opened = await openConversation(scope, peerId!);
      const pinned = await preferences.local.get(opened.pinKey);
      if (!current) return;
      pinKey = opened.pinKey;
      code = opened.conversation.safetyCode;
      verified = Boolean(pinned);
    })().catch(() => {});
    return () => { current = false; };
  });

  function show() {
    confirmation = "";
    error = "";
    open = true;
  }

  async function verify(event: SubmitEvent) {
    event.preventDefault();
    if (verified || !code || pending) return;
    if (confirmation.replace(/[\s-]/g, "").toLowerCase() !== code) {
      error = t("dm.conversation.codesDiffer");
      return;
    }
    pending = true;
    error = "";
    try {
      const expected = code;
      await preferences.transaction("rw", preferences.local, async () => {
        const pinned = await preferences.local.get(pinKey);
        if (pinned && pinned.value !== expected) throw new Error(t("dm.conversation.identityChanged"));
        if (!pinned) await preferences.local.add({ key: pinKey, value: expected });
      });
      confirmation = "";
      verified = true;
      open = false;
    } catch (cause) {
      error = messageFrom(cause);
    } finally {
      pending = false;
    }
  }
</script>

{#if code}
  <IconButton label={verified ? $_("dm.conversation.safetyCode") : $_("dm.conversation.verifySafetyCode")} onclick={show}>
    {#if verified}<ShieldCheck size={18} class="text-success" aria-hidden="true" />{:else}<LockKeyhole size={18} aria-hidden="true" />{/if}
  </IconButton>
{/if}

<Modal bind:open title={$_("dm.conversation.compareTitle")} dismissible={!pending}
  description={verified ? $_("dm.conversation.verifiedDescription") : $_("dm.conversation.compareDescription", { name })}>
  {#snippet icon()}<LockKeyhole size={20} aria-hidden="true" />{/snippet}
  {#if error}<p class="form-error" role="alert">{error}</p>{/if}
  <form class="dialog-form" onsubmit={verify}>
    <p class="key-display font-mono select-all">{grouped}</p>
    {#if !verified}
      <label>{$_("dm.conversation.codeFromContact")}
        <Input required bind:value={confirmation} spellcheck={false} autocomplete="off" disabled={pending} />
      </label>
    {/if}
    <div class="dialog-actions">
      <Button variant="outline" onclick={() => { open = false; }} disabled={pending}>{$_("common.back")}</Button>
      {#if !verified}
        <Button type="submit" disabled={pending}>{pending ? $_("dm.conversation.verifying") : $_("dm.conversation.verifySafetyCode")}</Button>
      {/if}
    </div>
  </form>
</Modal>
