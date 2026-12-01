/** A recording format this device supports and the audio file extension its memos are named with. */
export type VoiceMemoFormat = { mimeType: string; extension: "weba" | "ogg" | "m4a" };

// `.weba` rather than `.webm`: attachments named `.webm` are shown in the video player.
const formats: readonly VoiceMemoFormat[] = [
  { mimeType: "audio/webm;codecs=opus", extension: "weba" },
  { mimeType: "audio/ogg;codecs=opus", extension: "ogg" },
  { mimeType: "audio/mp4", extension: "m4a" },
];

export const voiceMemoBitsPerSecond = 32000;
export const maxVoiceMemoMs = 300000;
/** Presses shorter than this are taps, which explain how to record instead of sending. */
export const voiceMemoTapMs = 400;

/** The first memo format `supported` accepts, such as `MediaRecorder.isTypeSupported`. */
export function voiceMemoFormat(supported: (type: string) => boolean): VoiceMemoFormat | undefined {
  return formats.find(({ mimeType }) => supported(mimeType));
}

const pad = (value: number) => String(value).padStart(2, "0");

/** A memo's file name from its local recording time, such as `voice-memo-2026-12-02-090507.weba`. */
export function voiceMemoName(format: VoiceMemoFormat, at: Date) {
  const date = `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`;
  const time = `${pad(at.getHours())}${pad(at.getMinutes())}${pad(at.getSeconds())}`;
  return `voice-memo-${date}-${time}.${format.extension}`;
}

/** A playback or recording time as `m:ss`; unknown lengths read as `0:00`. */
export function memoClock(seconds: number) {
  const whole = Number.isFinite(seconds) && seconds > 0 ? Math.floor(seconds) : 0;
  return `${Math.floor(whole / 60)}:${pad(whole % 60)}`;
}

/** The longest memo that fits the attachment limit at the recording bitrate, leaving room for container overhead. */
export function voiceMemoLimitMs(maxBytes: number) {
  return Math.min(maxVoiceMemoMs, Math.floor(maxBytes * 8 * 0.9 / voiceMemoBitsPerSecond * 1000));
}

/** Whether a held pointer has slid more than `slack` pixels beyond the button, which cancels the memo. */
export function outsideHold(button: { left: number; right: number; top: number; bottom: number }, x: number, y: number, slack = 24) {
  return x < button.left - slack || x > button.right + slack || y < button.top - slack || y > button.bottom + slack;
}

/**
 * Why `play()` was refused. WebKit refuses playback started after an await, outside the click, as `NotAllowedError`;
 * the recording is fine and the next click plays it.
 */
export function playFailure(error: unknown): "blocked" | "failed" {
  return error instanceof DOMException && error.name === "NotAllowedError" ? "blocked" : "failed";
}

/** What letting go of the record button does. */
export function releaseOutcome(heldMs: number, cancelled: boolean): "send" | "tooShort" | "cancel" {
  if (cancelled) return "cancel";
  return heldMs < voiceMemoTapMs ? "tooShort" : "send";
}

/** Records one memo from a microphone stream. Stopping or cancelling ends every track of the stream. */
export class VoiceMemoRecorder {
  readonly #chunks: Blob[] = [];
  #done = false;

  private constructor(private readonly stream: MediaStream, private readonly recorder: MediaRecorder,
    private readonly format: VoiceMemoFormat) {
    recorder.addEventListener("dataavailable", (event) => { if (event.data.size) this.#chunks.push(event.data); });
  }

  static start(stream: MediaStream, format: VoiceMemoFormat) {
    const recorder = new MediaRecorder(stream, { mimeType: format.mimeType, audioBitsPerSecond: voiceMemoBitsPerSecond });
    const memo = new VoiceMemoRecorder(stream, recorder, format);
    recorder.start(1000);
    return memo;
  }

  /** Ends the recording and resolves with the audio once the recorder has handed over its last data. */
  stop(): Promise<Blob> {
    if (this.#done) return Promise.reject(new Error("Recording already ended"));
    this.#done = true;
    return new Promise((resolve, reject) => {
      this.recorder.addEventListener("stop", () => {
        this.#release();
        resolve(new Blob(this.#chunks, { type: this.format.mimeType.split(";", 1)[0] }));
      }, { once: true });
      this.recorder.addEventListener("error", () => { this.#release(); reject(new Error("Recording failed")); }, { once: true });
      this.recorder.stop();
    });
  }

  /** Ends the recording and discards it. */
  cancel() {
    if (this.#done) return;
    this.#done = true;
    if (this.recorder.state !== "inactive") this.recorder.stop();
    this.#release();
  }

  #release() {
    for (const track of this.stream.getTracks()) track.stop();
  }
}
