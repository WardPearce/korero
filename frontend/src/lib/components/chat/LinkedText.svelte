<script lang="ts">
  import { textLinkParts } from "#lib/chat/rich-chat";

  /** Inline plain text whose web addresses are clickable; `onlink` decides how a clicked address opens. */
  let { text, onlink }: { text: string; onlink: (url: string) => void } = $props();
  const parts = $derived(textLinkParts(text));
</script>

{#each parts as part, index (index)}{#if part.url}{@const url = part.url}<button type="button" role="link" class="linked-text" onclick={() => onlink(url)}>{part.text}</button>{:else}{part.text}{/if}{/each}

<style>
  .linked-text { display: inline; color: var(--primary); text-align: inherit; text-decoration: underline; overflow-wrap: anywhere; }
</style>
