<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Image, Play } from "@lucide/svelte";
  import { untrack } from "svelte";
  import { attachmentPreview, type AttachmentRef } from "#lib/chat/chat-attachments";
  import { getChatDisplay } from "#lib/chat/chat-display";
  import type { MediaKind } from "#lib/chat/embeds";
  import { nearChatViewport } from "#lib/chat/preview-viewport";
  import MediaViewer from "./MediaViewer.svelte";

  /** Images and videos sent together in one message, shown as a grid that opens a viewer. */
  let { files }: { files: (AttachmentRef & { kind: MediaKind })[] } = $props();

  const display = getChatDisplay();
  let requested = $state(false);
  let nearby = $state(false);
  const showing = $derived(display.value.previewMedia || requested);
  let urls = $state<Record<number, string>>({});
  let failed = $state<Record<number, true>>({});
  const shown = $derived(files.filter(({ index }) => !failed[index]));
  const loaded = $derived(shown.filter(({ index }) => urls[index]));
  let viewing = $state(false);
  let viewIndex = $state(0);
  const current = $derived(loaded[Math.min(viewIndex, loaded.length - 1)]);

  const sourceKey = $derived(files[0]?.source.key);

  // Keyed on the message's source: edits and reactions replace the message object without changing its files.
  $effect(() => {
    if (!showing || (!requested && !nearby)) return;
    void sourceKey;
    const request = new AbortController();
    const list = untrack(() => files);
    let active = true;
    const made: string[] = [];
    urls = {};
    failed = {};
    for (const file of list) {
      attachmentPreview(file, request.signal).then((blob) => {
        if (!active) return;
        const url = URL.createObjectURL(blob);
        made.push(url);
        urls[file.index] = url;
      }, () => { if (active) failed[file.index] = true; });
    }
    return () => {
      request.abort();
      active = false;
      urls = {};
      for (const url of made) URL.revokeObjectURL(url);
    };
  });

  function open(index: number) {
    const position = loaded.findIndex((file) => file.index === index);
    if (position < 0) return;
    viewIndex = position;
    viewing = true;
  }

  const step = (by: number) => () => { viewIndex = (viewIndex + by + loaded.length) % loaded.length; };
</script>

{#if shown.length}
  <div class="chat-gallery-wrap" {@attach (element) => nearChatViewport(element, () => { nearby = true; })}>
    {#if !showing}
      <button type="button" class="chat-embed-request" onclick={() => { requested = true; }}>
        <Image size={14} aria-hidden="true" />{$_("chat.embed.showGallery", { count: shown.length })}
      </button>
    {:else}
      <ul class="chat-gallery" data-count={Math.min(shown.length, 5)} aria-label={$_("chat.embed.gallery", { count: shown.length })}>
        {#each shown as file (file.index)}
          {@const url = urls[file.index]}
          <li>
            {#if !url}
              <div class="chat-gallery-loading" role="status" aria-label={$_("chat.embed.loading")}></div>
            {:else}
              <button type="button" class="chat-gallery-item" onclick={() => open(file.index)}
                aria-label={$_(file.kind === "image" ? "chat.embed.viewImage" : "chat.embed.playVideo", { name: file.name })}>
                {#if file.kind === "image"}
                  <img src={url} alt={file.name} loading="lazy" decoding="async" draggable="false" onerror={() => { failed[file.index] = true; }} />
                {:else}
                  <!-- Only metadata loads, for the first frame; the video plays in the viewer. -->
                  <video src={url} muted preload="metadata" playsinline tabindex="-1" aria-hidden="true"></video>
                  <span class="chat-gallery-play" aria-hidden="true"><Play size={18} /></span>
                {/if}
              </button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
{/if}
{#if current}
  <MediaViewer bind:open={viewing} src={urls[current.index]!} alt={current.name} kind={current.kind}
    position={loaded.length > 1 ? $_("chat.embed.position", { index: viewIndex + 1, count: loaded.length }) : undefined}
    onprevious={loaded.length > 1 ? step(-1) : undefined} onnext={loaded.length > 1 ? step(1) : undefined} />
{/if}

<style>
  .chat-gallery-wrap { margin-top: 6px; }
  .chat-gallery {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 4px;
    width: min(100%, 26rem);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .chat-gallery[data-count="2"], .chat-gallery[data-count="4"] { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  /* Three files: one large tile beside two stacked ones. */
  .chat-gallery[data-count="3"] { grid-template-columns: 2fr 1fr; grid-template-rows: repeat(2, minmax(0, 1fr)); }
  .chat-gallery[data-count="3"] li:first-child { grid-row: span 2; }
  .chat-gallery li { min-width: 0; aspect-ratio: 1; }
  .chat-gallery[data-count="3"] li:first-child { aspect-ratio: auto; }
  .chat-gallery-item, .chat-gallery-loading {
    position: relative;
    display: block;
    width: 100%;
    height: 100%;
    padding: 0;
    border-radius: var(--radius-sm);
    background: var(--muted);
    overflow: hidden;
  }
  .chat-gallery-item { cursor: zoom-in; }
  .chat-gallery-item:focus-visible { outline: var(--focus-ring); outline-offset: var(--focus-ring-offset); }
  .chat-gallery-item img, .chat-gallery-item video { display: block; width: 100%; height: 100%; object-fit: cover; pointer-events: none; }
  .chat-gallery-play {
    position: absolute;
    inset: 50% auto auto 50%;
    display: grid;
    place-items: center;
    width: 2.5rem;
    height: 2.5rem;
    border-radius: 999px;
    background: rgb(0 0 0 / .6);
    color: white;
    translate: -50% -50%;
  }
  .chat-gallery-loading { animation: chat-gallery-pulse 1.4s ease-in-out infinite; }
  @keyframes chat-gallery-pulse { 50% { opacity: .55; } }
  @media (prefers-reduced-motion: reduce) { .chat-gallery-loading { animation: none; } }
</style>
