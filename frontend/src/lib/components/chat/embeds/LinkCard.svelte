<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { describeTimestamp, formatTimestamp } from "#lib/chat/chat-timestamps";
  import { timeFormat } from "#lib/time-format";
  import { previewSeconds, type LinkPreview } from "#lib/chat/link-previews";
  import ImageEmbed from "./ImageEmbed.svelte";
  import PreviewImage from "./PreviewImage.svelte";
  import VideoPlayer from "./VideoPlayer.svelte";

  let { preview, url, origin, thumbnails, open }: {
    preview: LinkPreview;
    /** The link as written in the message; the preview may describe a redirect target. */
    url: string;
    /** The server that fetches the preview's images, so their hosts do not see the reader. */
    origin: string;
    thumbnails: boolean;
    open: (url: string) => void;
  } = $props();
  let imageFailed = $state(false);
  let iconFailed = $state(false);
  const host = $derived(URL.parse(preview.url)?.hostname.replace(/^www\./, "") ?? "");
  const site = $derived(preview.siteName ?? host);
  const showImage = $derived(thumbnails && preview.image && !imageFailed);
  const video = $derived(thumbnails ? preview.video : null);
  const large = $derived(Boolean(video) || (showImage && preview.largeImage));
  const published = $derived(previewSeconds(preview.publishedAt));
</script>

<article class={["chat-link-card", { large }]} style:--link-accent={preview.themeColor ?? undefined}>
  <div class="chat-link-text">
    <p class="chat-link-site">
      {#if thumbnails && preview.icon && !iconFailed}
        <PreviewImage {origin} url={preview.icon} onerror={() => { iconFailed = true; }}>
          {#snippet children(src)}
            {#if src}<img class="chat-link-icon" {src} alt="" decoding="async" onerror={() => { iconFailed = true; }} />{/if}
          {/snippet}
        </PreviewImage>
      {/if}
      <span class="truncate">{site}</span>
      {#if preview.author && preview.author !== site}<span aria-hidden="true">·</span><span class="truncate">{preview.author}</span>{/if}
    </p>
    {#if preview.title}
      <button type="button" role="link" class="chat-link-title" onclick={() => open(url)}>{preview.title}</button>
    {/if}
    {#if preview.description}<p class="chat-link-description">{preview.description}</p>{/if}
    {#if published !== undefined}
      <Tooltip text={describeTimestamp(published, $timeFormat)}>{#snippet child({ props })}
        <time {...props} class="chat-link-date" datetime={preview.publishedAt}>{formatTimestamp(published, "D", Date.now(), $timeFormat)}</time>
      {/snippet}</Tooltip>
    {/if}
  </div>
  {#if video}
    <PreviewImage {origin} url={showImage ? preview.image : null} onerror={() => { imageFailed = true; }}>
      {#snippet children(poster)}<VideoPlayer src={video} title={preview.title ?? site} {poster} deferUntilPlay />{/snippet}
    </PreviewImage>
  {:else if showImage}
    <PreviewImage {origin} url={preview.image} onerror={() => { imageFailed = true; }}>
      {#snippet children(src)}
        {#if src && large}
          <ImageEmbed {src} alt={preview.title ?? site} onopenoriginal={() => open(url)} onerror={() => { imageFailed = true; }} />
        {:else if src}
          <img class="chat-link-thumbnail" {src} alt="" decoding="async" onerror={() => { imageFailed = true; }} />
        {/if}
      {/snippet}
    </PreviewImage>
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
  .chat-link-card.large { flex-direction: column; align-items: stretch; gap: 10px; }
  .chat-link-text { display: grid; gap: 3px; flex: 1; min-width: 0; }
  .chat-link-site {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    color: var(--muted-foreground);
    font-size: var(--type-caption);
  }
  .chat-link-icon { flex: none; width: 16px; height: 16px; border-radius: 3px; object-fit: contain; }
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
  .chat-link-date { color: var(--muted-foreground); font-size: var(--type-caption); }
  .chat-link-thumbnail {
    flex: none;
    width: 5rem;
    height: 5rem;
    border-radius: var(--radius-sm);
    object-fit: cover;
    background: var(--muted);
  }
  .chat-link-card.large :global(.chat-image) { max-width: 100%; }
</style>
