<script lang="ts">
  import { LockKeyhole, ShieldCheck } from "@lucide/svelte";
  import IconButton from "#lib/components/IconButton.svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import { messageFrom } from "#lib/connection/client";
  import { _, t } from "#lib/i18n";

  let { code, name, verified, onverify, voice = false }: {
    code: string;
    name: string;
    verified: boolean;
    onverify: () => Promise<void>;
    voice?: boolean;
  } = $props();
  let open = $state(false);
  let confirmation = $state("");
  let error = $state("");
  let pending = $state(false);
  const grouped = $derived(code.match(/.{4}/g)?.join(" ") ?? "");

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
      await onverify();
      confirmation = "";
      open = false;
    } catch (cause) {
      error = messageFrom(cause);
    } finally {
      pending = false;
    }
  }
</script>

{#if code}
  {#if voice && !verified}
    <Button type="button" variant="outline" size="sm" onclick={show}>{$_("call.verify")}</Button>
  {:else}
    <IconButton label={verified ? (voice ? $_("call.verified") : $_("dm.conversation.safetyCode")) : $_("dm.conversation.verifySafetyCode")} onclick={show}>
      {#if verified}<ShieldCheck size={18} class="text-success" aria-hidden="true" />{:else}<LockKeyhole size={18} aria-hidden="true" />{/if}
    </IconButton>
  {/if}
{/if}

<Modal bind:open title={voice ? $_("call.verifyTitle", { name }) : $_("dm.conversation.compareTitle")} dismissible={!pending}
  description={verified ? $_("dm.conversation.verifiedDescription") : voice ? $_("call.verifyHint", { name }) : $_("dm.conversation.compareDescription", { name })}>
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
