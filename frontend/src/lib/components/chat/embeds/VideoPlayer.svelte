<script lang="ts" module>
  /** Registers the Video.js elements on first use so the player stays out of the startup bundle. */
  let elements: Promise<unknown> | undefined;
  function loadElements() {
    elements ??= Promise.all([import("@videojs/html/video/player"), import("@videojs/html/video/neutral-skin")]);
    return elements;
  }
</script>

<script lang="ts">
  import { _ } from "#lib/i18n";

  let { src, title, poster }: { src: string; title: string; poster?: string } = $props();
  let ready = $state(false);
  let failed = $state(false);

  $effect(() => {
    let current = true;
    loadElements().then(() => { if (current) ready = true; }, () => { if (current) failed = true; });
    return () => { current = false; };
  });

  /**
   * Pauses any playback the viewer did not ask for. There is no autoplay attribute, but a player script or browser
   * setting could still start a video, so play is only allowed once someone has pressed or keyed into this player.
   * Page-wide user activation is not enough: a click that switched channels would otherwise let a new embed play.
   */
  function playOnlyOnRequest(element: HTMLElement) {
    let requested = false;
    const request = (event: Event) => {
      if (event instanceof KeyboardEvent && event.key === "Tab") return;
      requested = true;
    };
    // `play` does not bubble, so it is caught on the way down to the video.
    const guard = (event: Event) => {
      if (!(event.target instanceof HTMLMediaElement)) return;
      event.target.autoplay = false;
      if (!requested) event.target.pause();
    };
    element.addEventListener("pointerdown", request, true);
    element.addEventListener("keydown", request, true);
    element.addEventListener("play", guard, true);
    return () => {
      element.removeEventListener("pointerdown", request, true);
      element.removeEventListener("keydown", request, true);
      element.removeEventListener("play", guard, true);
    };
  }
</script>

<!-- Video never plays on its own: no autoplay, only metadata loads, and playback nobody asked for is paused. -->
<div class="chat-video" role="group" aria-label={title} {@attach playOnlyOnRequest}>
  {#if failed}
    <!-- svelte-ignore a11y_media_has_caption -->
    <video {src} {poster} controls preload="metadata" playsinline></video>
  {:else if ready}
    <video-player>
      <video-neutral-skin class="chat-video-skin">
        <!-- svelte-ignore a11y_media_has_caption -->
        <video {src} {poster} preload="metadata" playsinline aria-label={title}></video>
      </video-neutral-skin>
    </video-player>
  {:else}
    <div class="chat-video-loading" aria-label={$_("chat.embed.loading")}></div>
  {/if}
</div>

<style>
  .chat-video {
    width: min(100%, 28rem);
    aspect-ratio: 16 / 9;
    border-radius: var(--radius-md);
    background: black;
    overflow: hidden;
  }
  .chat-video video { width: 100%; height: 100%; }
  .chat-video-loading { width: 100%; height: 100%; background: var(--muted); }
  .chat-video :global(.chat-video-skin) {
    display: block;
    width: 100%;
    height: 100%;
    --media-accent-color: var(--primary);
    --media-accent-text-color: var(--primary-foreground);
    --media-border-color: var(--border);
    --media-border-radius: var(--radius-md);
    --media-focus-ring-color: var(--ring);
    --media-font-family: inherit;
    --media-object-fit: contain;
    --media-scale-unit: calc(14px * var(--text-scale));
  }
</style>
