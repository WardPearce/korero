<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Mic } from "@lucide/svelte";
  import Tooltip from "#lib/components/Tooltip.svelte";
  import { Button } from "#lib/components/ui/button/index.js";
  import { getAudioSettings } from "#lib/media/audio.svelte";
  import { openMicrophone } from "#lib/media/desktop-audio";
  import { outsideHold, releaseOutcome, voiceMemoFormat, voiceMemoLimitMs, voiceMemoName, VoiceMemoRecorder } from "#lib/media/voice-memo";

  /**
   * Hold to record a voice memo; letting go sends it. Sliding off the button, Escape, the pointer being taken away,
   * the window losing focus or the button being disabled cancels, so a release that never arrives sends nothing.
   * Space or Enter held down records from the keyboard.
   */
  let { disabled, maxBytes, onsend, onerror, recording = $bindable(null) }: {
    disabled: boolean;
    /** The largest file the server accepts, which also caps the memo's length. */
    maxBytes: number;
    onsend: (file: File) => Promise<void>;
    onerror: (message: string) => void;
    /** Set while recording, for the composer's recording strip. */
    recording?: { elapsedMs: number } | null;
  } = $props();

  const audioSettings = getAudioSettings();
  const format = typeof MediaRecorder === "function" && typeof navigator !== "undefined" && typeof navigator.mediaDevices?.getUserMedia === "function"
    ? voiceMemoFormat((type) => MediaRecorder.isTypeSupported(type)) : undefined;

  type Session = { pressedAt: number; startedAt: Date; ended: boolean; recorder?: VoiceMemoRecorder; timer?: ReturnType<typeof setInterval> };
  let session: Session | undefined;
  let active = $state(false);

  async function press() {
    if (!format || disabled || session) return;
    const current: Session = { pressedAt: performance.now(), startedAt: new Date(), ended: false };
    session = current;
    active = true;
    let stream: MediaStream;
    try {
      stream = await openMicrophone(audioSettings.profile);
    } catch {
      if (!current.ended) end(current);
      onerror($_("chat.composer.voiceMemoMicrophone"));
      return;
    }
    // Let go, or cancelled, while the microphone was opening.
    if (current.ended) {
      for (const track of stream.getTracks()) track.stop();
      return;
    }
    try {
      current.recorder = VoiceMemoRecorder.start(stream, format);
    } catch {
      for (const track of stream.getTracks()) track.stop();
      end(current);
      onerror($_("chat.composer.voiceMemoMicrophone"));
      return;
    }
    const limit = voiceMemoLimitMs(maxBytes);
    recording = { elapsedMs: 0 };
    current.timer = setInterval(() => {
      const elapsedMs = performance.now() - current.pressedAt;
      if (elapsedMs >= limit) void release(false);
      else recording = { elapsedMs };
    }, 200);
  }

  function end(current: Session) {
    current.ended = true;
    clearInterval(current.timer);
    if (session === current) session = undefined;
    active = false;
    recording = null;
  }

  /** Finishes the press: sends, cancels, or explains that the button must be held. */
  async function release(cancelled: boolean) {
    const current = session;
    if (!current || current.ended) return;
    end(current);
    const outcome = releaseOutcome(performance.now() - current.pressedAt, cancelled);
    const recorder = current.recorder;
    if (outcome !== "send" || !recorder || !format) {
      recorder?.cancel();
      if (outcome !== "cancel") onerror($_("chat.composer.voiceMemoHold"));
      return;
    }
    let blob: Blob;
    try {
      blob = await recorder.stop();
    } catch {
      onerror($_("chat.composer.voiceMemoMicrophone"));
      return;
    }
    if (blob.size) await onsend(new File([blob], voiceMemoName(format, current.startedAt), { type: blob.type }));
  }

  function slidAway(event: PointerEvent) {
    const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
    return outsideHold(bounds, event.clientX, event.clientY);
  }

  function pointerDown(event: PointerEvent) {
    if (event.button !== 0) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    void press();
  }

  /** Sliding off the button while holding it cancels the memo. */
  function pointerMove(event: PointerEvent) {
    if (session && slidAway(event)) void release(true);
  }

  function keyDown(event: KeyboardEvent) {
    if (event.key === "Escape" && session) { event.preventDefault(); void release(true); return; }
    if ((event.key !== " " && event.key !== "Enter") || event.repeat) return;
    event.preventDefault();
    void press();
  }

  function keyUp(event: KeyboardEvent) {
    if (event.key !== " " && event.key !== "Enter") return;
    event.preventDefault();
    void release(false);
  }

  // Escape anywhere, switching away from the window or app, and leaving the page all discard the memo.
  $effect(() => {
    const escape = (event: KeyboardEvent) => { if (event.key === "Escape" && session) void release(true); };
    const away = () => { if (session) void release(true); };
    const hidden = () => { if (document.visibilityState === "hidden") away(); };
    window.addEventListener("keydown", escape);
    window.addEventListener("blur", away);
    document.addEventListener("visibilitychange", hidden);
    return () => {
      window.removeEventListener("keydown", escape);
      window.removeEventListener("blur", away);
      document.removeEventListener("visibilitychange", hidden);
      void release(true);
    };
  });

  // A disabled button may never hear the release.
  $effect(() => {
    if (disabled) void release(true);
  });
</script>

{#if format}
  <Tooltip text={active ? undefined : $_("chat.composer.voiceMemo")}>{#snippet child({ props })}
    <Button {...props} type="button" variant="outline" size="icon" class={["icon-button", "voice-memo-button", active && "recording"]}
      aria-label={$_("chat.composer.voiceMemo")} aria-pressed={active} {disabled}
      onpointerdown={pointerDown} onpointermove={pointerMove} onpointerup={(event: PointerEvent) => void release(slidAway(event))}
      onpointercancel={() => void release(true)} onlostpointercapture={() => void release(true)}
      onblur={() => void release(true)} onkeydown={keyDown} onkeyup={keyUp}
      oncontextmenu={(event: MouseEvent) => event.preventDefault()}>
      <Mic size={17} />
    </Button>
  {/snippet}</Tooltip>
{/if}

<style>
  :global(.voice-memo-button) { touch-action: none; user-select: none; -webkit-user-select: none; -webkit-touch-callout: none; }
  :global(.voice-memo-button.recording) { background: var(--destructive); border-color: var(--destructive); color: var(--primary-foreground); }
</style>
