<script lang="ts" module>
  /** The attachment playing now; starting another pauses it, so only one recording plays at a time. */
  let playing: HTMLAudioElement | undefined;
</script>

<script lang="ts">
  import { _ } from "#lib/i18n";
  import { LoaderCircle, Pause, Play } from "@lucide/svelte";
  import { tick } from "svelte";
  import { attachmentPreview, type AttachmentRef } from "#lib/chat/chat-attachments";
  import { announceEmbedSize } from "#lib/chat/follow-embeds";
  import { memoClock as clock, playFailure } from "#lib/media/voice-memo";

  /** An audio attachment, such as a voice memo. Its bytes load the first time it is played. */
  let { file }: { file: AttachmentRef } = $props();

  let audio = $state<HTMLAudioElement>();
  let url = $state<string>();
  let loading = $state(false);
  let failed = $state(false);
  let paused = $state(true);
  let position = $state(0);
  let duration = $state(0);
  /** Set once the player leaves the page, so a download that finishes later is discarded. */
  let destroyed = false;

  // Leaving stops playback and frees the downloaded recording. The parent keys this player by file.
  $effect(() => () => {
    destroyed = true;
    audio?.pause();
    if (playing === audio) playing = undefined;
    if (url) URL.revokeObjectURL(url);
  });

  function once(element: HTMLAudioElement, type: string) {
    return new Promise<void>((resolve, reject) => {
      element.addEventListener(type, () => resolve(), { once: true });
      element.addEventListener("error", () => reject(element.error), { once: true });
    });
  }

  /**
   * Waits for the length to be known. Recordings made by `MediaRecorder` in WebM carry no duration, so the browser
   * reports Infinity until it has read to the end: seeking far past the end makes it do so.
   */
  async function measure(element: HTMLAudioElement) {
    if (element.readyState < HTMLMediaElement.HAVE_METADATA) await once(element, "loadedmetadata");
    if (!Number.isFinite(element.duration)) {
      const measured = once(element, "durationchange");
      element.currentTime = 1e9;
      await measured;
      element.currentTime = 0;
    }
    duration = Number.isFinite(element.duration) ? element.duration : 0;
  }

  async function load(element: HTMLAudioElement) {
    loading = true;
    try {
      const blob = await attachmentPreview(file);
      if (destroyed) return false;
      url = URL.createObjectURL(blob);
      await tick();
      await measure(element);
      return true;
    } catch {
      if (!destroyed) failed = true;
      return false;
    } finally {
      loading = false;
    }
  }

  async function toggle() {
    const element = audio;
    if (!element || loading) return;
    if (!element.paused) { element.pause(); return; }
    if (!url && !await load(element)) return;
    // Refused for want of a gesture (WebKit, after the download): it stays paused and the next click plays it.
    element.play().catch((error: unknown) => { if (playFailure(error) === "failed") failed = true; });
  }

  function started() {
    if (playing && playing !== audio) playing.pause();
    playing = audio;
    paused = false;
  }

  function seek(event: Event & { currentTarget: HTMLInputElement }) {
    if (!audio || !url) return;
    audio.currentTime = Number(event.currentTarget.value);
    position = audio.currentTime;
  }
</script>

<div class="audio-attachment" {@attach announceEmbedSize}>
  <audio bind:this={audio} src={url} preload="metadata" onplay={started} onpause={() => { paused = true; }}
    onended={() => { paused = true; position = 0; if (audio) audio.currentTime = 0; }}
    ontimeupdate={() => { if (audio && Number.isFinite(audio.duration)) position = audio.currentTime; }}
    ondurationchange={() => { if (audio && Number.isFinite(audio.duration)) duration = audio.duration; }}></audio>
  <button type="button" class="audio-toggle" disabled={failed}
    aria-label={$_(paused ? "chat.embed.playAudio" : "chat.embed.pauseAudio", { name: file.name })} onclick={() => void toggle()}>
    {#if loading}<LoaderCircle size={16} class="animate-spin" aria-hidden="true" />
    {:else if paused}<Play size={16} aria-hidden="true" />
    {:else}<Pause size={16} aria-hidden="true" />{/if}
  </button>
  {#if failed}
    <span class="audio-error" role="status">{$_("chat.embed.audioFailed")}</span>
  {:else}
    <input type="range" class="audio-position" min="0" max={duration || 1} step="0.01" value={position}
      disabled={!url || !duration} aria-label={$_("chat.embed.audioPosition")} aria-valuetext={`${clock(position)} / ${clock(duration)}`}
      oninput={seek} style:--progress={`${duration ? position / duration * 100 : 0}%`} />
    <span class="audio-time">{clock(position)}{#if duration}{` / ${clock(duration)}`}{/if}</span>
  {/if}
</div>

<style>
  .audio-attachment {
    display: flex;
    align-items: center;
    gap: 10px;
    width: min(100%, 22rem);
    margin-top: 6px;
    padding: 6px 12px 6px 6px;
    border-radius: 999px;
    background: var(--muted);
  }
  .audio-toggle {
    display: inline-grid;
    flex: none;
    place-items: center;
    width: 2rem;
    height: 2rem;
    border-radius: 999px;
    background: var(--primary);
    color: var(--primary-foreground);
  }
  .audio-toggle:disabled { opacity: .5; }
  .audio-toggle:focus-visible { outline: 2px solid var(--ring); outline-offset: 2px; }
  .audio-position {
    flex: 1;
    min-width: 0;
    height: 4px;
    border-radius: 999px;
    appearance: none;
    background: linear-gradient(to right, var(--primary) var(--progress), color-mix(in srgb, var(--foreground) 20%, transparent) var(--progress));
    cursor: pointer;
  }
  .audio-position:disabled { cursor: default; }
  .audio-position::-webkit-slider-thumb { width: 12px; height: 12px; border-radius: 999px; appearance: none; background: var(--primary); }
  .audio-position::-moz-range-thumb { width: 12px; height: 12px; border: 0; border-radius: 999px; background: var(--primary); }
  .audio-time { flex: none; color: var(--muted-foreground); font-size: var(--type-caption); font-variant-numeric: tabular-nums; }
  .audio-error { flex: 1; color: var(--muted-foreground); font-size: var(--type-caption); }
</style>
