<script lang="ts" generics="Item">
  import { tick, untrack, type Snippet } from "svelte";

  let { items, keyFor, viewport, row }: {
    items: readonly Item[];
    keyFor: (item: Item) => string;
    viewport: HTMLDivElement | undefined;
    row: Snippet<[Item, number]>;
  } = $props();

  const estimate = 56;
  const overscan = 450;
  const heights = new Map<string, number>();
  const mounted = new Map<Element, string>();
  let measureVersion = $state(0);
  let top = $state(0);
  let height = $state(600);
  let observer: ResizeObserver | undefined;
  let scrollRequest = 0;
  let pendingScroll = false;

  const index = $derived.by(() => {
    void measureVersion;
    const positions = new Map<string, number>();
    const keys: string[] = [];
    const offsets = [0];
    for (const item of items) {
      const key = keyFor(item);
      positions.set(key, keys.length);
      keys.push(key);
      offsets.push(offsets.at(-1)! + (heights.get(key) ?? estimate));
    }
    return { keys, positions, offsets, total: offsets.at(-1)! };
  });
  type Layout = typeof index;
  let previous: Layout | undefined;
  let previousHeight = 0;

  function indexAt(layout: Layout, position: number) {
    let low = 0;
    let high = layout.keys.length;
    while (low < high) {
      const middle = Math.floor((low + high) / 2);
      if (layout.offsets[middle + 1]! <= position) low = middle + 1;
      else high = middle;
    }
    return low;
  }

  const start = $derived(indexAt(index, Math.max(0, top - overscan)));
  const end = $derived(Math.min(items.length, indexAt(index, top + height + overscan) + 1));

  function clamp(position: number, layout = index) {
    return Math.max(0, Math.min(position, layout.total - height));
  }

  function moveTo(position: number) {
    const request = ++scrollRequest;
    const target = top = clamp(position);
    pendingScroll = true;
    return tick().then(() => {
      if (request !== scrollRequest) return;
      if (viewport?.clientHeight) viewport.scrollTop = target;
      pendingScroll = false;
    });
  }

  function reconcile(layout: Layout, visibleHeight: number) {
    const old = previous;
    const oldHeight = previousHeight;
    previous = layout;
    previousHeight = visibleHeight;
    if (!old || !old.keys.length) {
      void moveTo(layout.total);
      return;
    }
    for (const key of heights.keys()) {
      if (!layout.positions.has(key)) heights.delete(key);
    }
    const newTail = old.keys.at(-1) !== layout.keys.at(-1);
    const nearLatest = old.total - top - oldHeight <= (newTail ? 90 : 2);
    if (nearLatest) {
      const bottom = clamp(layout.total, layout);
      if (bottom !== top) void moveTo(bottom);
      return;
    }
    const first = indexAt(old, top);
    // Keep the same row at the same screen position when history is prepended or an embed resizes.
    for (let i = first; i < old.keys.length; i++) {
      const position = layout.positions.get(old.keys[i]!);
      if (position === undefined) continue;
      const offset = clamp(layout.offsets[position]! + top - old.offsets[i]!, layout);
      if (offset !== top) void moveTo(offset);
      return;
    }
    if (top > clamp(top, layout)) void moveTo(top);
  }

  $effect.pre(() => {
    const layout = index;
    const visibleHeight = height;
    untrack(() => reconcile(layout, visibleHeight));
  });

  $effect(() => {
    const element = viewport;
    if (!element) return;
    let width = element.clientWidth;
    let visible = Boolean(element.clientHeight);
    const scroll = () => {
      if (!pendingScroll && element.clientHeight) top = element.scrollTop;
    };
    const resize = new ResizeObserver(() => {
      if (!element.clientHeight) {
        visible = false;
        return;
      }
      const nextWidth = element.clientWidth;
      if (width && width !== nextWidth) {
        heights.clear();
        for (const [node, key] of mounted) {
          const size = node.getBoundingClientRect().height;
          if (size) heights.set(key, size);
        }
        measureVersion++;
      }
      if (!visible) element.scrollTop = top;
      visible = true;
      width = nextWidth;
      height = element.clientHeight;
    });
    element.addEventListener("scroll", scroll, { passive: true });
    resize.observe(element);
    return () => {
      element.removeEventListener("scroll", scroll);
      resize.disconnect();
    };
  });

  function measure(element: HTMLDivElement, key: string) {
    mounted.set(element, key);
    observer ??= new ResizeObserver((entries) => {
      let changed = false;
      for (const entry of entries) {
        const id = mounted.get(entry.target);
        const size = entry.contentRect.height;
        if (id === undefined || !size || heights.get(id) === size) continue;
        heights.set(id, size);
        changed = true;
      }
      if (changed) measureVersion++;
    });
    observer.observe(element);
    return () => {
      mounted.delete(element);
      observer?.unobserve(element);
      if (!mounted.size) {
        observer?.disconnect();
        observer = undefined;
      }
    };
  }

  export async function latest() {
    await tick();
    await moveTo(index.total);
  }

  export async function reveal(key: string) {
    await tick();
    const position = index.positions.get(key);
    if (position === undefined) return;
    const middle = (index.offsets[position]! + index.offsets[position + 1]!) / 2;
    await moveTo(middle - height / 2);
  }
</script>

<div aria-hidden="true" style:height={`${index.offsets[start]}px`}></div>
{#each items.slice(start, end) as item, offset (keyFor(item))}
  {@const key = keyFor(item)}
  <div class="timeline-row" {@attach (element) => measure(element, key)}>
    {@render row(item, start + offset)}
  </div>
{/each}
<div aria-hidden="true" style:height={`${index.total - index.offsets[end]!}px`}></div>

<style>
  .timeline-row { display: flow-root; }
</style>
