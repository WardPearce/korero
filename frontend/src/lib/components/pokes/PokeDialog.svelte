<script lang="ts">
  import { BellRing } from "@lucide/svelte";
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { Input } from "#lib/components/ui/input/index.js";
  import { tooFastMessage, type PokeCenter, type PokeTarget } from "#lib/pokes/pokes.svelte";
  import { _ } from "#lib/i18n";

  let { pokes, target, maxLength, onclose }: {
    pokes: PokeCenter;
    target: PokeTarget;
    maxLength: number;
    onclose: () => void;
  } = $props();

  const presets = $derived([$_("pokes.dialog.presetJoinVoice"), $_("pokes.dialog.presetCheckMessages"), $_("pokes.dialog.presetGotMinute")]);
  /** Counts are shown once the message nears the server's limit. */
  const counterThreshold = 40;
  const counterId = $props.id();
  let draft = $state("");
  let error = $state("");
  let input = $state<HTMLInputElement | null>(null);
  const sending = $derived(pokes.isSending(target));
  const wait = $derived(pokes.cooldown(target.origin));
  const remaining = $derived(maxLength - draft.length);

  // The cooldown message counts down live and disappears when sending is allowed again.
  const shownError = $derived(wait ? tooFastMessage(wait) : error);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (sending || wait) return;
    error = "";
    const failure = await pokes.send(target, draft);
    // A rate-limit failure starts a cooldown, which shows its own countdown instead.
    if (failure) error = pokes.cooldown(target.origin) ? "" : failure;
    else onclose();
  }

  function usePreset(text: string) {
    draft = text.slice(0, maxLength);
    input?.focus();
  }
</script>

<Modal bind:open={() => true, (open) => { if (!open) onclose(); }}
  title={$_("pokes.dialog.title", { name: target.displayName })} description={$_("pokes.dialog.description")} dismissible={!sending}>
  {#snippet icon()}<BellRing size={21} aria-hidden="true" />{/snippet}
  <form class="dialog-form" onsubmit={submit}>
    <label>{$_("pokes.dialog.message")}
      <Input autofocus bind:ref={input} maxlength={maxLength} bind:value={draft} disabled={sending}
        aria-describedby={remaining <= counterThreshold ? counterId : undefined} />
    </label>
    <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label={$_("pokes.dialog.presetsLabel")}>
      {#each presets as preset (preset)}
        <Button type="button" size="xs" variant="outline" disabled={sending} aria-pressed={draft === preset} onclick={() => usePreset(preset)}>{preset}</Button>
      {/each}
      {#if remaining <= counterThreshold}
        <span id={counterId} class="ml-auto text-xs tabular-nums {remaining <= 0 ? 'text-destructive' : 'text-muted-foreground'}">
          {draft.length}/{maxLength}
        </span>
      {/if}
    </div>
    {#if shownError}<p class="form-error" role="alert">{shownError}</p>{/if}
    <div class="dialog-actions">
      <Button type="button" variant="outline" disabled={sending} onclick={onclose}>{$_("common.cancel")}</Button>
      <Button type="submit" disabled={sending || wait > 0}>{sending ? $_("pokes.dialog.sending") : wait ? $_("pokes.dialog.wait", { seconds: wait }) : $_("pokes.dialog.send")}</Button>
    </div>
  </form>
</Modal>
