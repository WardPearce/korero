<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Image } from "@lucide/svelte";
  import { getChatDisplay } from "#lib/chat/chat-display";
  import { messageLinks } from "#lib/chat/embeds";
  import { announceEmbedSize } from "#lib/chat/follow-embeds";
  import LinkEmbed from "./LinkEmbed.svelte";

  let { text, html, origin, onlink }: {
    text: string;
    html?: string | null;
    origin: string;
    /** Opens a link after confirmation; links open directly without it. */
    onlink?: (url: string) => void;
  } = $props();

  const display = getChatDisplay();
  const links = $derived(messageLinks(text, html ?? undefined));
  let requested = $state(false);
  const showing = $derived(display.value.previewMedia || requested);

  function open(url: string) {
    if (onlink) onlink(url);
    else window.open(url, "_blank", "noopener,noreferrer");
  }
</script>

{#if links.length}
  <div class="chat-embeds" {@attach announceEmbedSize}>
    {#if showing}
      {#each links as url (url)}
        <LinkEmbed {url} {origin} thumbnails={showing} {open} />
      {/each}
    {:else}
      <button type="button" class="chat-embed-request" onclick={() => { requested = true; }}>
        <Image size={14} aria-hidden="true" />{$_("chat.embed.showPreviews", { count: links.length })}
      </button>
    {/if}
  </div>
{/if}

<style>
  .chat-embeds { display: grid; justify-items: start; gap: 6px; margin-top: 6px; }
  .chat-embeds:not(:has(*)) { display: none; }
  :global(.chat-embed-request) {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--muted-foreground);
    font-size: var(--type-small);
  }
  :global(.chat-embed-request:hover) { color: var(--foreground); text-decoration: underline; }
</style>
