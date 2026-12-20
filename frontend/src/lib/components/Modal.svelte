<script lang="ts">
  import { _ } from "#lib/i18n";
  import { X } from "@lucide/svelte";
  import { Portal } from "bits-ui";
  import type { Snippet } from "svelte";
  import IconButton from "./IconButton.svelte";

  let {
    open = $bindable(false),
    title,
    description = "",
    children,
    icon,
    dismissible = true,
    target,
    class: className = "",
  }: {
    open: boolean;
    title: string;
    description?: string;
    children: Snippet;
    icon?: Snippet;
    dismissible?: boolean;
    target?: HTMLElement;
    class?: string;
  } = $props();

  const id = $props.id();
  let pressedBackdrop = false;

  function syncDialog(dialog: HTMLDialogElement) {
    if (open && !dialog.open) dialog.showModal();
    if (!open && dialog.open) dialog.close();
  }

  function dismiss() {
    if (dismissible) open = false;
  }
</script>

<Portal to={target} disabled={!target}>
  <dialog {@attach syncDialog} class={["app-dialog", className]} aria-labelledby={id + "-title"} aria-describedby={description ? id + "-description" : undefined}
    oncancel={(event) => { event.preventDefault(); dismiss(); }}
    onpointerdown={(event) => { pressedBackdrop = event.target === event.currentTarget; }}
    onclick={(event) => { if (pressedBackdrop && event.target === event.currentTarget) dismiss(); }}>
    <div class="dialog-body">
      <header class="dialog-heading">
        {#if icon}<div class="dialog-icon">{@render icon()}</div>{/if}
        <h2 id={id + "-title"}>{title}</h2>
        {#if dismissible}
          <IconButton label={$_("common.closeDialog")} onclick={dismiss}><X size={18} aria-hidden="true" /></IconButton>
        {/if}
      </header>
      {#if description}<p id={id + "-description"} class="dialog-description">{description}</p>{/if}
      {@render children()}
    </div>
  </dialog>
</Portal>
