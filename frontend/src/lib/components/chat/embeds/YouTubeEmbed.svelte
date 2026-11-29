<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Play } from "@lucide/svelte";

  let { id, start = 0, title, thumbnail }: {
    id: string;
    start?: number;
    title?: string | null;
    /** Show YouTube's thumbnail before playing; without it nothing is requested from YouTube until the click. */
    thumbnail: boolean;
  } = $props();
  let playing = $state(false);
  const label = $derived(title || $_("chat.embed.youtube"));
  // The privacy-enhanced host sets no cookies until playback. Autoplay is only requested after the
  // reader presses play, so the video starts without a second click.
  const embed = $derived(`https://www.youtube-nocookie.com/embed/${encodeURIComponent(id)}?${new URLSearchParams({
    autoplay: "1", rel: "0", playsinline: "1", ...(start ? { start: String(start) } : {}),
  })}`);
</script>

<div class="chat-youtube">
  {#if playing}
    <iframe src={embed} title={label} referrerpolicy="strict-origin-when-cross-origin" allowfullscreen
      allow="autoplay; encrypted-media; picture-in-picture; fullscreen"
      sandbox="allow-scripts allow-same-origin allow-presentation allow-popups allow-popups-to-escape-sandbox"></iframe>
  {:else}
    <button type="button" class="chat-youtube-poster" aria-label={$_("chat.embed.playVideo", { name: label })} onclick={() => { playing = true; }}>
      {#if thumbnail}
        <img src="https://i.ytimg.com/vi/{encodeURIComponent(id)}/hqdefault.jpg" alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer" />
      {/if}
      <span class="chat-youtube-play" aria-hidden="true"><Play size={22} fill="currentColor" /></span>
      {#if !thumbnail}<span class="chat-youtube-hint">{$_("chat.embed.youtubeHint")}</span>{/if}
    </button>
  {/if}
</div>

<style>
  .chat-youtube {
    width: min(100%, 28rem);
    aspect-ratio: 16 / 9;
    border-radius: var(--radius-md);
    background: black;
    overflow: hidden;
  }
  .chat-youtube iframe { display: block; width: 100%; height: 100%; border: 0; }
  .chat-youtube-poster {
    position: relative;
    display: grid;
    place-items: center;
    align-content: center;
    gap: 8px;
    width: 100%;
    height: 100%;
    padding: 0;
    color: white;
  }
  .chat-youtube-poster img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .chat-youtube-play {
    position: relative;
    display: grid;
    place-items: center;
    width: 3.4rem;
    height: 3.4rem;
    border-radius: 999px;
    background: color-mix(in srgb, var(--background) 72%, transparent);
    color: var(--primary);
    transition: transform 120ms ease-out, background 120ms ease-out;
  }
  .chat-youtube-poster:hover .chat-youtube-play { transform: scale(1.06); background: var(--background); }
  .chat-youtube-poster:focus-visible { outline: var(--focus-ring); outline-offset: calc(-1 * var(--focus-ring-offset) - 2px); }
  .chat-youtube-hint { position: relative; color: var(--muted-foreground); font-size: var(--type-small); }
  @media (prefers-reduced-motion: reduce) { .chat-youtube-play { transition: none; } }
</style>
