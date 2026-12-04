<script lang="ts">
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { Heart, MessageCircle, Repeat2 } from "@lucide/svelte";
  import { _, locale } from "#lib/i18n";
  import { timeFormat } from "#lib/time-format";
  import { describeTimestamp, formatTimestamp } from "#lib/chat/chat-timestamps";
  import { compactCount, previewSeconds, type LinkPreviewPost } from "#lib/chat/link-previews";
  import ImageEmbed from "./ImageEmbed.svelte";
  import PreviewImage from "./PreviewImage.svelte";
  import VideoPlayer from "./VideoPlayer.svelte";

  let { post, url, origin, thumbnails, open }: {
    post: LinkPreviewPost;
    /** The link as written in the message. */
    url: string;
    /** The server that fetches the post's images. Videos contact X when the reader presses play. */
    origin: string;
    /** Load the avatar and media. */
    thumbnails: boolean;
    open: (url: string) => void;
  } = $props();
  let avatarFailed = $state(false);
  let failedMedia = $state<string[]>([]);
  const media = $derived(thumbnails ? post.media.filter((item) => !failedMedia.includes(item.url)) : []);
  const published = $derived(previewSeconds(post.publishedAt));
  const counts = $derived([
    { label: "chat.embed.post.replies", value: post.replies, icon: MessageCircle },
    { label: "chat.embed.post.reposts", value: post.reposts, icon: Repeat2 },
    { label: "chat.embed.post.likes", value: post.likes, icon: Heart },
  ].filter((entry): entry is typeof entry & { value: number } => entry.value !== null));
  const name = $derived($_("chat.embed.post.by", { name: post.authorName, handle: post.authorHandle }));
</script>

<article class="chat-post-card" aria-label={name}>
  <header class="chat-post-author">
    {#if thumbnails && post.authorAvatar && !avatarFailed}
      <PreviewImage {origin} url={post.authorAvatar} onerror={() => { avatarFailed = true; }}>
        {#snippet children(src)}
          {#if src}<img class="chat-post-avatar" {src} alt="" decoding="async" onerror={() => { avatarFailed = true; }} />{/if}
        {/snippet}
      </PreviewImage>
    {/if}
    <div class="chat-post-names">
      <button type="button" role="link" class="chat-post-name truncate" onclick={() => open(url)}>{post.authorName}</button>
      <span class="chat-post-handle truncate">@{post.authorHandle}</span>
    </div>
    <span class="chat-post-site" aria-hidden="true">𝕏</span>
  </header>

  {#if post.text}<p class="chat-post-text">{post.text}</p>{/if}

  {#if media.length}
    <div class={["chat-post-media", { grid: media.length > 1 }]}>
      {#each media as item, index (item.url)}
        {#if item.type === "image"}
          <PreviewImage {origin} url={item.url} onerror={() => { failedMedia = [...failedMedia, item.url]; }}>
            {#snippet children(src)}
              {#if src}
                <ImageEmbed {src} alt={$_("chat.embed.post.media", { index: index + 1, name: post.authorName })}
                  onopenoriginal={() => open(item.url)} onerror={() => { failedMedia = [...failedMedia, item.url]; }} />
              {/if}
            {/snippet}
          </PreviewImage>
        {:else}
          <PreviewImage {origin} url={item.thumbnail}>
            {#snippet children(poster)}
              <VideoPlayer src={item.url} title={$_("chat.embed.post.media", { index: index + 1, name: post.authorName })} {poster} deferUntilPlay />
            {/snippet}
          </PreviewImage>
        {/if}
      {/each}
    </div>
  {/if}

  {#if post.quote}
    <button type="button" role="link" class="chat-post-quote" onclick={() => open(post.quote!.url)}
      aria-label={$_("chat.embed.post.quote", { name: post.quote.authorName, handle: post.quote.authorHandle })}>
      <span class="chat-post-quote-author">
        <span class="chat-post-name truncate">{post.quote.authorName}</span>
        <span class="chat-post-handle truncate">@{post.quote.authorHandle}</span>
      </span>
      {#if post.quote.text}<span class="chat-post-quote-text">{post.quote.text}</span>{/if}
      {#if post.quote.media.length}
        <span class="chat-post-handle">{$_("chat.embed.post.mediaCount", { count: post.quote.media.length })}</span>
      {/if}
    </button>
  {/if}

  {#if counts.length || published !== undefined}
    <footer class="chat-post-footer">
      {#each counts as entry (entry.label)}
        <Tooltip text={$_(entry.label, { count: entry.value })}>{#snippet child({ props })}
          <span {...props} class="chat-post-count">
            <entry.icon size={14} aria-hidden="true" />
            <span aria-hidden="true">{compactCount(entry.value, $locale)}</span>
            <span class="sr-only">{$_(entry.label, { count: entry.value })}</span>
          </span>
        {/snippet}</Tooltip>
      {/each}
      {#if published !== undefined}
        <Tooltip text={describeTimestamp(published, $timeFormat)}>{#snippet child({ props })}
          <time {...props} class="chat-post-date" datetime={post.publishedAt}>{formatTimestamp(published, "f", Date.now(), $timeFormat)}</time>
        {/snippet}</Tooltip>
      {/if}
    </footer>
  {/if}
</article>

<style>
  .chat-post-card {
    display: grid;
    gap: 8px;
    width: min(100%, 28rem);
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-inline-start: 3px solid var(--foreground);
    border-radius: var(--radius-md);
    background: var(--card);
  }
  .chat-post-author { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .chat-post-avatar { flex: none; width: 2.25rem; height: 2.25rem; border-radius: 50%; object-fit: cover; background: var(--muted); }
  .chat-post-names { display: grid; flex: 1; min-width: 0; line-height: 1.25; }
  .chat-post-name { font-weight: 600; text-align: start; }
  button.chat-post-name:hover { text-decoration: underline; }
  button.chat-post-name:focus-visible { outline: var(--focus-ring); outline-offset: var(--focus-ring-offset); border-radius: var(--radius-sm); }
  .chat-post-handle { color: var(--muted-foreground); font-size: var(--type-small); }
  .chat-post-site { flex: none; color: var(--muted-foreground); font-size: 1.1em; line-height: 1; }
  .chat-post-text { white-space: pre-wrap; overflow-wrap: anywhere; }
  .chat-post-media { display: grid; gap: 4px; }
  .chat-post-media.grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .chat-post-media :global(.chat-image) { max-width: 100%; }
  .chat-post-media.grid :global(.chat-image) { width: 100%; height: 100%; }
  .chat-post-media.grid :global(.chat-image img) { width: 100%; height: 9rem; object-fit: cover; }
  .chat-post-media :global(.chat-video) { width: 100%; }
  .chat-post-quote {
    display: grid;
    gap: 2px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    text-align: start;
  }
  .chat-post-quote:hover { background: var(--muted); }
  .chat-post-quote:focus-visible { outline: var(--focus-ring); outline-offset: var(--focus-ring-offset); }
  .chat-post-quote-author { display: flex; align-items: baseline; gap: 6px; min-width: 0; }
  .chat-post-quote-text {
    display: -webkit-box;
    overflow: hidden;
    font-size: var(--type-small);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
  }
  .chat-post-footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 14px;
    color: var(--muted-foreground);
    font-size: var(--type-caption);
  }
  .chat-post-count { display: inline-flex; align-items: center; gap: 4px; }
  .chat-post-date { margin-inline-start: auto; }
</style>
