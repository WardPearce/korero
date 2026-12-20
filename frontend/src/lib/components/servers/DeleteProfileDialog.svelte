<script lang="ts">
  import Modal from "#lib/components/Modal.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { _ } from "#lib/i18n";

  let { open = $bindable(false), name, deleting, error, ondelete }: {
    open?: boolean;
    name: string;
    deleting: boolean;
    error: string;
    ondelete: () => void;
  } = $props();
</script>

<Modal bind:open title={$_("settings.account.deleteProfileTitle", { server: name })}
  description={$_("settings.account.deleteProfileDescription")} dismissible={!deleting}>
  {#if error}<p class="form-error" role="alert">{error}</p>{/if}
  <div class="dialog-actions">
    <Button variant="outline" onclick={() => { open = false; }} disabled={deleting}>{$_("common.cancel")}</Button>
    <Button variant="destructive" onclick={ondelete} disabled={deleting}>
      {$_(deleting ? "settings.account.deletingProfile" : "settings.account.deleteProfile")}
    </Button>
  </div>
</Modal>
