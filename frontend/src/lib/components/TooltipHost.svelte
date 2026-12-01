<script lang="ts" module>
  /** Attribute read by the host; set it on DOM built outside Svelte (rendered message HTML). */
  export const tooltipAttribute = "data-tooltip";
</script>

<script lang="ts">
  import { Tooltip as TooltipPrimitive } from "bits-ui";
  import { onDestroy } from "svelte";
  import * as Tip from "#lib/components/ui/tooltip/index.js";

  // One shared tooltip for elements created imperatively, which can't render a Tooltip component.
  let { delay = 400 }: { delay?: number } = $props();

  let anchor = $state<HTMLElement | null>(null);
  let text = $state("");
  let open = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function targetOf(event: Event) {
    return event.target instanceof Element ? event.target.closest<HTMLElement>(`[${tooltipAttribute}]`) : null;
  }

  function show(element: HTMLElement, immediate: boolean) {
    clearTimeout(timer);
    const label = element.getAttribute(tooltipAttribute);
    if (!label) return hide();
    const reveal = () => { anchor = element; text = label; open = true; };
    if (immediate || open) reveal();
    else timer = setTimeout(reveal, delay);
  }

  function hide() {
    clearTimeout(timer);
    open = false;
  }

  function pointerOver(event: PointerEvent) {
    if (event.pointerType === "touch") return;
    const element = targetOf(event);
    if (element) { if (element !== anchor || !open) show(element, false); }
    else if (open || timer) hide();
  }

  function pointerOut(event: PointerEvent) {
    const element = targetOf(event);
    if (!element) return;
    const next = event.relatedTarget instanceof Node ? event.relatedTarget : null;
    if (!next || !element.contains(next)) hide();
  }

  function focusIn(event: FocusEvent) {
    const element = targetOf(event);
    if (element && element.matches(":focus-visible")) show(element, true);
  }

  onDestroy(() => clearTimeout(timer));
</script>

<svelte:document onpointerover={pointerOver} onpointerout={pointerOut} onfocusin={focusIn} onfocusout={hide}
  onpointerdown={hide} onscrollcapture={hide} onkeydown={(event) => { if (event.key === "Escape") hide(); }} />
<svelte:window onblur={hide} />

<TooltipPrimitive.Root bind:open={() => open && Boolean(anchor?.isConnected), (value) => { if (!value) hide(); }} disableHoverableContent>
  {#if anchor}
    <Tip.Content customAnchor={anchor} portalProps={{ to: anchor.closest("dialog") ?? "body" }}>{text}</Tip.Content>
  {/if}
</TooltipPrimitive.Root>
