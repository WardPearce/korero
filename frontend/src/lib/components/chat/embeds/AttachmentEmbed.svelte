<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Image } from "@lucide/svelte";
  import { untrack } from "svelte";
  import { attachmentPreview, type AttachmentRef } from "#lib/chat/chat-attachments";
  import { getChatDisplay } from "#lib/chat/chat-display";
  import { mediaKind } from "#lib/chat/embeds";
  import { nearChatViewport } from "#lib/chat/preview-viewport";
  import ImageEmbed from "./ImageEmbed.svelte";
  import VideoPlayer from "./VideoPlayer.svelte";

  let { file }: { file: AttachmentRef } = $props();

  const display = getChatDisplay();
  const name = $derived(file.name);
  const kind = $derived(mediaKind(name));
  let requested = $state(false);
  let nearby = $state(false);
  let url = $state<string>();
  let failed = $state(false);
  const showing = $derived(Boolean(kind) && (display.value.previewMedia || requested));

  const sourceKey = $derived(file.source.key);
  const index = $derived(file.index);

  // Keyed on the source and index: edits and reactions replace the message object without changing the file.
  $effect(() => {
    if (!showing || (!requested && !nearby)) return;
    void sourceKey;
    const request = new AbortController();
    const ref = { source: untrack(() => file.source), index, name: untrack(() => file.name) };
    let current = true;
    let objectUrl: string | undefined;
    failed = false;
    attachmentPreview(ref, request.signal).then((blob) => {
      if (!current) return;
      objectUrl = URL.createObjectURL(blob);
      url = objectUrl;
    }, () => { if (current) failed = true; });
    return () => {
      request.abort();
      current = false;
      url = undefined;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  });
</script>

{#if kind && !failed}
  <div class="chat-attachment-preview" {@attach (element) => nearChatViewport(element, () => { nearby = true; })}>
    {#if !showing}
      <button type="button" class="chat-embed-request" onclick={() => { requested = true; }}>
        <Image size={14} aria-hidden="true" />{$_(kind === "image" ? "chat.embed.showImage" : "chat.embed.showVideo")}
      </button>
    {:else if !url}
      <div class={["chat-attachment-loading", kind]} aria-label={$_("chat.embed.loading")} role="status"></div>
    {:else if kind === "image"}
      <ImageEmbed src={url} alt={name} onerror={() => { failed = true; }} />
    {:else}
      <VideoPlayer src={url} title={name} />
    {/if}
  </div>
{/if}

<style>
  .chat-attachment-preview { margin-top: 6px; }
  .chat-attachment-loading {
    width: min(100%, 16rem);
    height: 9rem;
    border-radius: var(--radius-md);
    background: var(--muted);
    animation: chat-embed-pulse 1.4s ease-in-out infinite;
  }
  .chat-attachment-loading.video { width: min(100%, 28rem); height: auto; aspect-ratio: 16 / 9; }
  @keyframes chat-embed-pulse { 50% { opacity: .55; } }
  @media (prefers-reduced-motion: reduce) { .chat-attachment-loading { animation: none; } }
</style>
