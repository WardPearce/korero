<script lang="ts">
  import { directMediaKind, youtubeVideo } from "#lib/chat/embeds";
  import { linkPreview, type LinkPreview } from "#lib/chat/link-previews";
  import ImageEmbed from "./ImageEmbed.svelte";
  import LinkCard from "./LinkCard.svelte";
  import PostCard from "./PostCard.svelte";
  import VideoPlayer from "./VideoPlayer.svelte";
  import YouTubeEmbed from "./YouTubeEmbed.svelte";

  let { url, origin, thumbnails, open }: {
    url: string;
    origin: string;
    /** Load third-party images and thumbnails; YouTube still waits for a click either way. */
    thumbnails: boolean;
    open: (url: string) => void;
  } = $props();

  const youtube = $derived(youtubeVideo(url));
  const direct = $derived(youtube ? undefined : directMediaKind(url));
  let preview = $state.raw<LinkPreview | null>(null);
  let imageFailed = $state(false);

  $effect(() => {
    preview = null;
    imageFailed = false;
    if (youtube || direct) return;
    let current = true;
    void linkPreview(origin, url).then((result) => { if (current) preview = result; });
    return () => { current = false; };
  });

  const name = $derived(URL.parse(url)?.pathname.split("/").pop() || url);
</script>

{#if youtube}
  <YouTubeEmbed id={youtube.id} start={youtube.start} thumbnail={thumbnails} />
{:else if (direct ?? preview?.kind) === "image"}
  {#if !imageFailed}
    <ImageEmbed src={preview?.url ?? url} alt={name} onopenoriginal={() => open(url)} onerror={() => { imageFailed = true; }} />
  {/if}
{:else if (direct ?? preview?.kind) === "video"}
  <VideoPlayer src={preview?.url ?? url} title={name} />
{:else if preview?.kind === "post" && preview.post}
  <PostCard post={preview.post} {url} {thumbnails} {open} />
{:else if preview}
  <LinkCard {preview} {url} {thumbnails} {open} />
{/if}
