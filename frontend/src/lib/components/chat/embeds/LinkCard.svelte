<script lang="ts">
  import type { LinkPreview } from "#lib/chat/link-previews";

  let { preview, url, thumbnails, open }: {
    preview: LinkPreview;
    /** The link as written in the message; the preview may describe a redirect target. */
    url: string;
    thumbnails: boolean;
    open: (url: string) => void;
  } = $props();
  let imageFailed = $state(false);
  const host = $derived(URL.parse(preview.url)?.hostname.replace(/^www\./, "") ?? "");
  const showImage = $derived(thumbnails && preview.image && !imageFailed);
</script>

<article class="chat-link-card" style:--link-accent={preview.themeColor ?? undefined}>
  <div class="chat-link-text">
    <p class="chat-link-site truncate">{preview.siteName ?? host}</p>
    {#if preview.title}
      <button type="button" role="link" class="chat-link-title" onclick={() => open(url)}>{preview.title}</button>
    {/if}
    {#if preview.description}<p class="chat-link-description">{preview.description}</p>{/if}
  </div>
  {#if showImage}
    <img src={preview.image} alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer" onerror={() => { imageFailed = true; }} />
  {/if}
</article>

<style>
  .chat-link-card {
    --link-accent: var(--border);
    display: flex;
    gap: 12px;
    align-items: flex-start;
    width: min(100%, 28rem);
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-inline-start: 3px solid var(--link-accent);
    border-radius: var(--radius-md);
    background: var(--card);
  }
  .chat-link-text { display: grid; gap: 3px; flex: 1; min-width: 0; }
  .chat-link-site { color: var(--muted-foreground); font-size: var(--type-caption); }
  .chat-link-title {
    display: -webkit-box;
    overflow: hidden;
    color: var(--primary);
    font-weight: 600;
    text-align: start;
    overflow-wrap: anywhere;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }
  .chat-link-title:hover { text-decoration: underline; }
  .chat-link-title:focus-visible { outline: var(--focus-ring); outline-offset: var(--focus-ring-offset); border-radius: var(--radius-sm); }
  .chat-link-description {
    display: -webkit-box;
    overflow: hidden;
    color: color-mix(in srgb, var(--foreground) 80%, transparent);
    font-size: var(--type-small);
    overflow-wrap: anywhere;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
  }
  .chat-link-card img {
    flex: none;
    width: 5rem;
    height: 5rem;
    border-radius: var(--radius-sm);
    object-fit: cover;
    background: var(--muted);
  }
</style>
