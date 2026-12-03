<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import type { CustomEmoji } from "korero-chat/source";
  import { SvelteSet } from "svelte/reactivity";
  import CustomEmojiImage from "./CustomEmojiImage.svelte";

  let { items, label, size = "emoji", origin, onpick }: {
    items: readonly CustomEmoji[];
    /** The accessible name of each item's button and image. */
    label: (item: CustomEmoji) => string;
    size?: "emoji" | "sticker";
    origin?: string;
    onpick: (item: CustomEmoji) => void;
  } = $props();

  // Images load only once their button scrolls into view, so opening a large catalog
  // doesn't download every image at once.
  const visible = new SvelteSet<string>();

  function reveal(id: string) {
    return (element: HTMLElement) => {
      const observer = new IntersectionObserver((entries) => {
        if (!entries.some(({ isIntersecting }) => isIntersecting)) return;
        visible.add(id);
        observer.disconnect();
      }, { rootMargin: "64px" });
      observer.observe(element);
      return () => observer.disconnect();
    };
  }
</script>

<div class={["custom-grid", size]}>
  {#each items as item (item.id)}
    {@const name = label(item)}
    <Tooltip text={name}>{#snippet child({ props })}
    <button {...props} type="button" class="custom-item" aria-label={name} onclick={() => onpick(item)} {@attach reveal(item.id)}>
      {#if visible.has(item.id)}
        <CustomEmojiImage id={item.id} {origin} alt={name}>
          {#snippet fallback()}<span class="custom-placeholder" aria-hidden="true"></span>{/snippet}
        </CustomEmojiImage>
      {:else}
        <span class="custom-placeholder" aria-hidden="true"></span>
      {/if}
    </button>
    {/snippet}</Tooltip>
  {/each}
</div>

<style>
  .custom-grid {
    display: grid;
    gap: 2px;
    overflow-y: auto;
    padding: 6px;
  }
  .custom-grid.emoji { grid-template-columns: repeat(auto-fill, minmax(2.375rem, 1fr)); }
  .custom-grid.sticker { grid-template-columns: repeat(auto-fill, minmax(5.5rem, 1fr)); }
  .custom-item {
    display: flex;
    align-items: center;
    justify-content: center;
    aspect-ratio: 1;
    border-radius: var(--radius-sm);
  }
  .custom-item:hover { background: var(--control-hover); }
  .custom-item:focus-visible { outline: 2px solid var(--ring); outline-offset: -2px; }
  .custom-item :global(img) { max-width: 80%; max-height: 80%; object-fit: contain; }
  .custom-placeholder { width: 60%; height: 60%; border-radius: var(--radius-sm); background: var(--muted); opacity: .4; }
</style>
