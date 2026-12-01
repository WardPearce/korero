<script lang="ts" module>
  import { createAttachmentKey, type Attachment } from "svelte/attachments";

  export type TooltipTriggerProps = { [key: string]: unknown; [key: symbol]: Attachment };

  // Turn bits-ui trigger props into props that are safe to spread *before* an element's own
  // attributes: event handlers move into an attachment (so the element's own `onclick` etc. don't
  // replace them), and `tabindex`/`disabled`/`type` are dropped so plain text never becomes a tab stop and links stay links.
  function triggerProps(props: Record<string | symbol, unknown>): TooltipTriggerProps {
    const result: TooltipTriggerProps = {};
    const listeners: [string, EventListener][] = [];
    for (const key of Reflect.ownKeys(props)) {
      const value = props[key];
      if (typeof key === "string" && key.startsWith("on") && typeof value === "function") {
        const listener = value as EventListener;
        // Removing a focused trigger fires `blur` synchronously while Svelte is still rendering, and
        // closing the tooltip then writes state mid-render (state_unsafe_mutation), so close after it.
        listeners.push(key === "onblur" ? ["blur", (event) => queueMicrotask(() => listener(event))] : [key.slice(2), listener]);
      }
      else if (key !== "tabindex" && key !== "disabled" && key !== "type") (result as Record<string | symbol, unknown>)[key] = value;
    }
    result[createAttachmentKey()] = (node: Element) => {
      for (const [type, listener] of listeners) node.addEventListener(type, listener);
      return () => { for (const [type, listener] of listeners) node.removeEventListener(type, listener); };
    };
    return result;
  }
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import * as Tip from "#lib/components/ui/tooltip/index.js";

  let {
    text,
    side = "top",
    child: renderChild,
  }: {
    /** Tooltip text; when empty the tooltip is disabled but the child still renders. */
    text?: string | null;
    side?: "top" | "right" | "bottom" | "left";
    /** Render the trigger element, spreading `props` before its own attributes. */
    child: Snippet<[{ props: TooltipTriggerProps }]>;
  } = $props();

  // Modal and fullscreen <dialog>s sit in the top layer, so the tooltip must portal inside them.
  // Looked up on open because triggers can move, e.g. into the fullscreen screen-share dialog.
  let trigger = $state<HTMLElement | null>(null);
  let dialog = $state<HTMLDialogElement>();
</script>

<Tip.Root disabled={!text} onOpenChange={(open) => { if (open) dialog = trigger?.closest("dialog") ?? undefined; }}>
  <Tip.Trigger bind:ref={trigger}>
    {#snippet child({ props })}{@render renderChild({ props: triggerProps(props) })}{/snippet}
  </Tip.Trigger>
  {#if text}<Tip.Content {side} portalProps={dialog ? { to: dialog } : undefined}>{text}</Tip.Content>{/if}
</Tip.Root>
