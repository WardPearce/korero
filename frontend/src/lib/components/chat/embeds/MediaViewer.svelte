<script lang="ts">
  import { _ } from "#lib/i18n";
  import { ChevronLeft, ChevronRight, ExternalLink, RotateCcw, X, ZoomIn, ZoomOut } from "@lucide/svelte";
  import IconButton from "#lib/components/IconButton.svelte";

  let { open = $bindable(false), src, alt, kind = "image", onopenoriginal, onprevious, onnext, position }: {
    open: boolean;
    src: string;
    alt: string;
    /** Videos play with native controls and cannot be zoomed. */
    kind?: "image" | "video";
    /** Opens the image's source page or file outside the app; the button is hidden without it. */
    onopenoriginal?: () => void;
    /** Show the previous or next item of a gallery; the buttons and arrow keys are absent without them. */
    onprevious?: () => void;
    onnext?: () => void;
    /** The item's place in its gallery, such as "2 of 5". */
    position?: string;
  } = $props();

  /** Below 1 the image shrinks under its fitted size; 1 is the fitted size the viewer opens at. */
  const minScale = 0.25;
  const maxScale = 8;
  const clickScale = 2.5;
  let scale = $state(1);
  let x = $state(0);
  let y = $state(0);
  let stage: HTMLDivElement | undefined;
  const pointers = new Map<number, { x: number; y: number }>();
  let pinchDistance = 0;
  let moved = false;

  function reset() {
    scale = 1;
    x = 0;
    y = 0;
  }

  function syncDialog(dialog: HTMLDialogElement) {
    if (open && !dialog.open) {
      reset();
      dialog.showModal();
    }
    if (!open && dialog.open) dialog.close();
  }

  /** Zooms to `next` while keeping the stage point (relative to its centre) under the same spot. */
  function zoomTo(next: number, pointX = 0, pointY = 0) {
    const target = Math.min(maxScale, Math.max(minScale, next));
    if (target <= 1) {
      // An image no larger than its fitted size has nothing to pan, so it stays centred.
      scale = target;
      x = 0;
      y = 0;
      return;
    }
    const ratio = target / scale;
    x = pointX - (pointX - x) * ratio;
    y = pointY - (pointY - y) * ratio;
    scale = target;
  }

  function fromCentre(clientX: number, clientY: number) {
    const bounds = stage!.getBoundingClientRect();
    return [clientX - bounds.left - bounds.width / 2, clientY - bounds.top - bounds.height / 2] as const;
  }

  /** Attached directly because wheel listeners must be non-passive to stop the page scrolling. */
  function wheelZoom(element: HTMLDivElement) {
    stage = element;
    const wheel = (event: WheelEvent) => {
      event.preventDefault();
      zoomTo(scale * Math.exp(-event.deltaY * (event.deltaMode === 1 ? 0.05 : 0.0015)), ...fromCentre(event.clientX, event.clientY));
    };
    element.addEventListener("wheel", wheel, { passive: false });
    return () => element.removeEventListener("wheel", wheel);
  }

  function pointerDown(event: PointerEvent) {
    if (event.button !== 0) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    moved = false;
    if (pointers.size === 2) {
      const [a, b] = [...pointers.values()];
      pinchDistance = Math.hypot(a!.x - b!.x, a!.y - b!.y);
    }
  }

  function pointerMove(event: PointerEvent) {
    const last = pointers.get(event.pointerId);
    if (!last) return;
    const current = { x: event.clientX, y: event.clientY };
    pointers.set(event.pointerId, current);
    if (pointers.size === 2) {
      const [a, b] = [...pointers.values()];
      const distance = Math.hypot(a!.x - b!.x, a!.y - b!.y);
      if (pinchDistance) zoomTo(scale * distance / pinchDistance, ...fromCentre((a!.x + b!.x) / 2, (a!.y + b!.y) / 2));
      pinchDistance = distance;
      moved = true;
    } else if (scale > 1) {
      x += current.x - last.x;
      y += current.y - last.y;
      if (Math.abs(current.x - last.x) + Math.abs(current.y - last.y) > 1) moved = true;
    }
  }

  function pointerUp(event: PointerEvent) {
    pointers.delete(event.pointerId);
    if (pointers.size < 2) pinchDistance = 0;
  }

  /** A click zooms in on the clicked point, or back to the fitted size when already zoomed; a pan or pinch is not a click. */
  function imageClick(event: MouseEvent) {
    if (moved) return;
    if (scale > 1) reset();
    else zoomTo(clickScale, ...fromCentre(event.clientX, event.clientY));
  }

  function videoClick(event: MouseEvent) {
    // A click on the empty area around the video closes the viewer, as a backdrop would.
    if (event.target === event.currentTarget) open = false;
  }

  function step(go: (() => void) | undefined) {
    if (!go) return;
    reset();
    go();
  }

  function keydown(event: KeyboardEvent) {
    // Arrow keys stay with a focused video's own controls, which use them to seek.
    const inVideo = event.target instanceof HTMLMediaElement;
    // A toolbar button's open tooltip cancels Escape to close itself, which would stop the dialog's
    // own cancel, so the viewer closes itself rather than needing a second Escape.
    if (event.key === "Escape") open = false;
    else if (event.key === "ArrowLeft" && onprevious && !inVideo) step(onprevious);
    else if (event.key === "ArrowRight" && onnext && !inVideo) step(onnext);
    else if (kind === "video") return;
    else if (event.key === "+" || event.key === "=") zoomTo(scale * 1.25);
    else if (event.key === "-") zoomTo(scale / 1.25);
    else if (event.key === "0") reset();
    else return;
    event.preventDefault();
  }
</script>

<dialog {@attach syncDialog} class="media-viewer" aria-label={alt} onclose={() => { open = false; }} onkeydown={keydown}>
  {#if open}
    <div class="media-viewer-toolbar">
      <span class="media-viewer-name truncate">{alt}</span>
      {#if position}<span class="media-viewer-position">{position}</span>{/if}
      {#if kind === "image"}
        <IconButton label={$_("chat.embed.zoomOut")} disabled={scale <= minScale} onclick={() => zoomTo(scale / 1.25)}><ZoomOut size={18} aria-hidden="true" /></IconButton>
        <output class="media-viewer-zoom" aria-label={$_("chat.embed.zoomLevel")}>{Math.round(scale * 100)}%</output>
        <IconButton label={$_("chat.embed.zoomIn")} disabled={scale >= maxScale} onclick={() => zoomTo(scale * 1.25)}><ZoomIn size={18} aria-hidden="true" /></IconButton>
        <IconButton label={$_("chat.embed.resetZoom")} disabled={scale === 1} onclick={reset}><RotateCcw size={17} aria-hidden="true" /></IconButton>
      {/if}
      {#if onopenoriginal}
        <IconButton label={$_("chat.embed.openOriginal")} onclick={onopenoriginal}><ExternalLink size={17} aria-hidden="true" /></IconButton>
      {/if}
      <IconButton label={$_("common.closeDialog")} onclick={() => { open = false; }}><X size={18} aria-hidden="true" /></IconButton>
    </div>
    {#if kind === "video"}
      <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
      <div class="media-viewer-stage video" onclick={videoClick}>
        <!-- svelte-ignore a11y_media_has_caption -->
        {#key src}<video {src} controls preload="metadata" playsinline aria-label={alt}></video>{/key}
      </div>
    {:else}
      <!-- Click, pointer and wheel gestures are shortcuts; the toolbar and +, - and 0 keys offer the same zoom. -->
      <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
      <div class={["media-viewer-stage", { zoomed: scale > 1 }]} {@attach wheelZoom} onclick={imageClick}
        onpointerdown={pointerDown} onpointermove={pointerMove} onpointerup={pointerUp} onpointercancel={pointerUp}>
        <img {src} {alt} draggable="false" referrerpolicy="no-referrer" style:transform="translate({x}px, {y}px) scale({scale})" />
      </div>
    {/if}
    {#if onprevious}
      <IconButton class="media-viewer-step previous" label={$_("chat.embed.previous")} onclick={() => step(onprevious)}><ChevronLeft size={22} aria-hidden="true" /></IconButton>
    {/if}
    {#if onnext}
      <IconButton class="media-viewer-step next" label={$_("chat.embed.next")} onclick={() => step(onnext)}><ChevronRight size={22} aria-hidden="true" /></IconButton>
    {/if}
  {/if}
</dialog>

<style>
  .media-viewer {
    width: 100vw;
    max-width: none;
    height: 100dvh;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--foreground);
    overflow: hidden;
  }
  .media-viewer[open] { position: relative; display: grid; grid-template-rows: auto minmax(0, 1fr); }
  .media-viewer :global(.media-viewer-step) {
    position: absolute;
    top: 50%;
    width: 2.75rem;
    height: 2.75rem;
    border-radius: 999px;
    background: color-mix(in srgb, var(--background) 75%, transparent);
    translate: 0 -50%;
  }
  .media-viewer :global(.media-viewer-step.previous) { left: calc(12px + var(--safe-area-inset-left)); }
  .media-viewer :global(.media-viewer-step.next) { right: calc(12px + var(--safe-area-inset-right)); }
  .media-viewer::backdrop { background: color-mix(in srgb, var(--background) 92%, black); }
  .media-viewer-toolbar {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: calc(8px + var(--safe-area-inset-top)) calc(10px + var(--safe-area-inset-right)) 8px calc(14px + var(--safe-area-inset-left));
    background: color-mix(in srgb, var(--background) 70%, transparent);
  }
  .media-viewer-name { flex: 1; min-width: 0; font-weight: 600; }
  .media-viewer-position { color: var(--muted-foreground); font-size: var(--type-small); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .media-viewer-zoom { min-width: 3.4em; color: var(--muted-foreground); font-size: var(--type-small); font-variant-numeric: tabular-nums; text-align: center; }
  .media-viewer-stage {
    display: grid;
    place-items: center;
    min-height: 0;
    padding: 12px calc(12px + var(--safe-area-inset-right)) calc(12px + var(--safe-area-inset-bottom)) calc(12px + var(--safe-area-inset-left));
    overflow: hidden;
    touch-action: none;
    cursor: zoom-in;
  }
  .media-viewer-stage.video { touch-action: auto; cursor: default; }
  .media-viewer-stage video { max-width: 100%; max-height: 100%; border-radius: var(--radius-sm); background: black; }
  .media-viewer-stage.zoomed { cursor: grab; }
  .media-viewer-stage.zoomed:active { cursor: grabbing; }
  .media-viewer-stage img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    border-radius: var(--radius-sm);
    user-select: none;
    transform-origin: center;
    will-change: transform;
  }
</style>
