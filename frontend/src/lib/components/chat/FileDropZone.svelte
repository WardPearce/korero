<script lang="ts">
  import { Paperclip } from "@lucide/svelte";
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * A chat pane that takes files dragged onto it, showing `label` over the pane while they can be dropped.
   * Channel and direct conversations share it.
   */
  let { label, accepts, ondropfiles, children, class: className, ...rest }: {
    label: string;
    /** Whether dropped files can join the draft now. */
    accepts: () => boolean;
    ondropfiles: (files: FileList) => void;
    children: Snippet;
  } & Omit<HTMLAttributes<HTMLElement>, "children"> = $props();

  let dropping = $state(false);

  const carriesFiles = (event: DragEvent) => event.dataTransfer?.types.includes("Files") ?? false;

  function dragOver(event: DragEvent) {
    if (!carriesFiles(event)) return;
    // Always cancelled, so a file dropped where it cannot attach is not opened in place of the app.
    event.preventDefault();
    dropping = accepts();
    event.dataTransfer!.dropEffect = dropping ? "copy" : "none";
  }

  function dragLeave(event: DragEvent & { currentTarget: HTMLElement }) {
    if (!(event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget))) dropping = false;
  }

  function drop(event: DragEvent) {
    if (!carriesFiles(event)) return;
    event.preventDefault();
    dropping = false;
    ondropfiles(event.dataTransfer!.files);
  }
</script>

<section {...rest} class={["file-drop-zone", className]} ondragover={dragOver} ondragleave={dragLeave} ondrop={drop}>
  {#if dropping}
    <div class="file-drop-overlay" aria-hidden="true">
      <Paperclip size={26} strokeWidth={1.5} />
      <strong>{label}</strong>
    </div>
  {/if}
  {@render children()}
</section>

<style>
  .file-drop-zone { position: relative; }
  .file-drop-overlay {
    position: absolute;
    inset: 8px;
    z-index: 20;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 8px;
    border: 2px dashed var(--primary);
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--background) 88%, transparent);
    color: var(--foreground);
    text-align: center;
    pointer-events: none;
  }
</style>
