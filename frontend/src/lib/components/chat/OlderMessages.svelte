<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Button } from "#lib/components/ui/button/index.js";
  import { messageFrom } from "#lib/connection/client";

  let { available, load, viewport }: {
    available: boolean;
    load: () => Promise<boolean>;
    viewport: HTMLDivElement | undefined;
  } = $props();

  let target = $state<HTMLDivElement>();
  let pending = $state(false);
  let error = $state("");
  let active = true;

  $effect(() => () => { active = false; });

  $effect(() => {
    if (!available || pending || error || !viewport || !target) return;
    const observer = new IntersectionObserver(([entry]) => {
      if (entry?.isIntersecting) void loadOlder();
    }, { root: viewport });
    observer.observe(target);
    return () => observer.disconnect();
  });

  async function loadOlder() {
    if (!available || pending) return;
    pending = true;
    error = "";
    try {
      await load();
    } catch (cause) {
      if (active) error = messageFrom(cause);
    } finally {
      if (active) pending = false;
    }
  }
</script>

<div bind:this={target} class="sentinel">
  {#if pending}
    <span class="status rounded-b-md bg-card px-2 py-1 text-center text-xs text-muted-foreground" role="status">
      {$_("chat.view.loading")}
    </span>
  {:else if error}
    <div class="status bg-card px-3 py-2">
      <p class="form-error" role="alert">{error}</p>
      <Button variant="outline" size="sm" onclick={loadOlder}>{$_("dm.conversation.retryHistory")}</Button>
    </div>
  {/if}
</div>

<style>
  .sentinel { position: absolute; inset: 0 0 auto; z-index: 1; display: grid; justify-items: center; height: 1px; }
  .status { align-self: start; }
</style>
