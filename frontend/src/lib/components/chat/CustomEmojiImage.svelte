<script lang="ts">
  import type { Snippet } from "svelte";
  import { getWorkspace } from "#lib/workspace";

  let { id, alt, origin, class: className = "", fallback }: {
    id: string;
    alt: string;
    origin?: string;
    class?: string;
    /** Shown while the image loads and when it can't be loaded, such as after the emoji is deleted. */
    fallback?: Snippet;
  } = $props();

  const workspace = getWorkspace();
  // The cache resolves to undefined rather than rejecting, so there is no error branch.
  const image = $derived(workspace.customEmojiImage(id, origin));
</script>

{#await image}
  {@render fallback?.()}
{:then source}
  {#if source}
    <img class={className} src={source} {alt} draggable="false" />
  {:else}
    {@render fallback?.()}
  {/if}
{/await}
