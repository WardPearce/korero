<script lang="ts">
  import { _ } from "#lib/i18n";
  import MediaViewer from "./MediaViewer.svelte";

  let { src, alt, onopenoriginal, onerror }: {
    src: string;
    alt: string;
    onopenoriginal?: () => void;
    /** The image could not be loaded or decoded. */
    onerror?: () => void;
  } = $props();
  let viewing = $state(false);
</script>

<button type="button" class="chat-image" aria-label={$_("chat.embed.viewImage", { name: alt })} onclick={() => { viewing = true; }}>
  <img {src} {alt} loading="lazy" decoding="async" referrerpolicy="no-referrer" draggable="false" {onerror} />
</button>
<MediaViewer bind:open={viewing} {src} {alt} {onopenoriginal} />

<style>
  .chat-image {
    display: block;
    max-width: min(100%, 26rem);
    padding: 0;
    border-radius: var(--radius-md);
    background: var(--muted);
    overflow: hidden;
    cursor: zoom-in;
  }
  .chat-image img { display: block; max-width: 100%; max-height: 20rem; min-height: 3rem; object-fit: contain; }
  .chat-image:focus-visible { outline: var(--focus-ring); outline-offset: var(--focus-ring-offset); }
</style>
