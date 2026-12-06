<script lang="ts">
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { _ } from "#lib/i18n";

  let { open = $bindable(false), name, removing, error, onremove }: {
    open?: boolean;
    name: string | undefined;
    removing: boolean;
    error: string;
    onremove: () => void;
  } = $props();
</script>

<Modal bind:open title={$_("app.removeTitle")} description={name ?? $_("app.removeDescription")} dismissible={!removing}>
  {#if error}<p class="form-error" role="alert">{error}</p>{/if}
  <div class="dialog-actions">
    <Button variant="outline" onclick={() => { open = false; }} disabled={removing}>{$_("common.cancel")}</Button>
    <Button variant="default" onclick={onremove} disabled={removing}>{removing ? $_("app.removing") : $_("app.removeServer")}</Button>
  </div>
</Modal>
