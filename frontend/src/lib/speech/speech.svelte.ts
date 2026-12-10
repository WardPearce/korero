import { formatTimestamp } from "#lib/chat/chat-timestamps";
import { readCustomSounds, sounds, type Sound } from "#lib/custom-sounds";
import { t } from "#lib/i18n";
import { readSoundSettings, sourceFor } from "#lib/sound-settings";
import { audioNow, decodeSoundFile, playSpeech, setSoundSpeaker, type SpeechPlayback } from "#lib/ui-sounds";
import { clipSpeed, clipUrl, clipVoice } from "./speech-clips";
import type { SpeechBackend, WorkerRequest, WorkerResponse } from "./speech-protocol";
import { readSpeechSettings, saveSpeechSettings, speakableText, type SpeechSettings } from "./speech-settings";

export type SpeechStatus = "idle" | "loading" | "ready" | "error";

type Chunk = { samples: Float32Array; sampleRate: number };
type Request = {
  id: number;
  text: string;
  key: string;
  voice: SpeechSettings["voice"];
  speed: number;
  /** A pre-recorded clip to play instead of generating `text`. */
  clip?: Chunk[];
  resolve: (spoken: boolean) => void;
  cancelled?: boolean;
};

/** Short phrases (event names, poke lines) are kept once generated, so repeats play at once. */
const cacheableLength = 120;
const cacheSize = 40;
/** Announcements waiting beyond this are dropped; stale "user connected" lines help no one. */
const maxQueued = 6;

/**
 * Speaks text on this device with Kokoro. Turning speech on loads the model into its worker and downloads it
 * into persistent cache on first use; subsequent loads use the on-device copy. Requests play one after another.
 */
class SpeechEngine {
  settings = $state.raw<SpeechSettings>(readSpeechSettings());
  /** False when the last settings change could not be stored. */
  saved = $state(true);
  status = $state<SpeechStatus>("idle");
  /** Download progress from 0 to 1 while the model loads for the first time. */
  progress = $state(0);
  error = $state("");
  backend = $state<SpeechBackend>();
  /** True while waiting for Kokoro's first generated audio chunk. */
  processing = $state(false);
  speaking = $state(false);

  private worker?: Worker;
  private loading?: Promise<boolean>;
  private files = new Map<string, { loaded: number; total: number }>();
  private queue: Request[] = [];
  private current?: Request;
  private chunks: Chunk[] = [];
  private playing: SpeechPlayback[] = [];
  private playhead = 0;
  /** Chunks play strictly in order, even while the audio graph is still starting. */
  private playChain = Promise.resolve();
  /** Bumped by `stop`, so chunks queued before it never play. */
  private generation = 0;
  private nextId = 1;
  private cache = new Map<string, Chunk[]>();
  /** Decoded pre-recorded clips, loaded on first use. */
  private clips = new Map<Sound, Promise<Chunk | undefined>>();
  private onReady?: (ok: boolean) => void;

  update(changes: Partial<SpeechSettings>) {
    this.settings = { ...this.settings, ...changes };
    this.saved = saveSpeechSettings(this.settings);
    if (changes.voice || changes.speed) this.cache.clear();
    if (changes.enabled === false) this.shutdown();
    else if (changes.enabled === true) void this.load();
  }

  /** Starts the worker and loads the model, downloading it on first use. Resolves false if it can't. */
  load(): Promise<boolean> {
    if (!this.settings.enabled) return Promise.resolve(false);
    if (this.status === "ready") return Promise.resolve(true);
    this.loading ??= new Promise<boolean>((resolve) => {
      this.status = "loading";
      this.error = "";
      this.progress = 0;
      this.files.clear();
      this.onReady = resolve;
      try {
        this.post({ type: "load" });
      } catch (error) {
        this.fail(error instanceof Error ? error.message : String(error));
      }
    }).finally(() => { this.loading = undefined; });
    return this.loading;
  }

  /** Reads `text` aloud after anything already queued. Resolves true once it has all been generated. */
  async speak(text: string): Promise<boolean> {
    const spoken = text.trim();
    if (!this.settings.enabled || !spoken) return false;
    if (this.queue.length >= maxQueued) return false;
    if (!await this.load()) return false;
    const { voice, speed } = this.settings;
    return new Promise<boolean>((resolve) => {
      this.queue.push({ id: this.nextId++, text: spoken, key: `${voice}|${speed}|${spoken}`, voice, speed, resolve });
      void this.next();
    });
  }

  /** Reads a chat message aloud, introduced by its sender. Interrupts whatever is being read. */
  readMessage(name: string, text: string) {
    this.stop();
    const body = speakableText(text, (seconds) => formatTimestamp(seconds));
    return this.speak(body ? t("speech.message", { name, text: body }) : t("speech.emptyMessage", { name }));
  }

  /**
   * Whether announcing `sound` needs Kokoro on this device: speech is on and the phrase differs from the recorded
   * line, or the voice or speed differs from the recording's. Otherwise the pre-recorded clip plays.
   */
  needsLiveSpeech(sound: Sound, phrase?: string) {
    const { enabled, voice, speed } = this.settings;
    if (!enabled) return false;
    const custom = phrase?.trim();
    return Boolean(custom && custom !== t(`speech.events.${sound}`)) || voice !== clipVoice || speed !== clipSpeed;
  }

  /**
   * Says a sound's event after anything already queued: its custom phrase with Kokoro when `needsLiveSpeech`,
   * otherwise its pre-recorded line, which is also the fallback when live speech fails.
   */
  async announce(sound: Sound, phrase?: string) {
    if (this.needsLiveSpeech(sound, phrase) && await this.speak(phrase?.trim() || t(`speech.events.${sound}`))) return true;
    return this.playClip(sound);
  }

  private async playClip(sound: Sound): Promise<boolean> {
    if (this.queue.length >= maxQueued) return false;
    const chunk = await this.clip(sound);
    if (!chunk) return false;
    return new Promise<boolean>((resolve) => {
      this.queue.push({ id: this.nextId++, text: "", key: "", voice: clipVoice as SpeechSettings["voice"], speed: clipSpeed, clip: [chunk], resolve });
      void this.next();
    });
  }

  private clip(sound: Sound) {
    let clip = this.clips.get(sound);
    if (!clip) {
      const url = clipUrl(sound);
      clip = !url ? Promise.resolve(undefined) : fetch(url)
        .then((response) => { if (!response.ok) throw new Error(`clip ${response.status}`); return response.arrayBuffer(); })
        .then(decodeSoundFile)
        .then((buffer) => ({ samples: buffer.getChannelData(0), sampleRate: buffer.sampleRate }))
        .catch(() => {
          this.clips.delete(sound);
          return undefined;
        });
      this.clips.set(sound, clip);
    }
    return clip;
  }

  /** Stops speaking and drops everything queued. */
  stop() {
    for (const request of this.queue) request.resolve(false);
    this.queue = [];
    if (this.current && !this.current.cancelled) {
      this.current.cancelled = true;
      try {
        this.post({ type: "cancel", id: this.current.id });
      } catch (error) {
        this.fail(error instanceof Error ? error.message : String(error));
      }
    }
    this.generation++;
    for (const playback of this.playing) playback.stop();
    this.playing = [];
    this.playhead = 0;
    this.processing = false;
    this.speaking = false;
  }

  private shutdown() {
    this.stop();
    this.current?.resolve(false);
    this.current = undefined;
    this.worker?.terminate();
    this.worker = undefined;
    this.onReady?.(false);
    this.onReady = undefined;
    this.status = "idle";
    this.progress = 0;
    this.error = "";
    this.backend = undefined;
    this.cache.clear();
  }

  private post(message: WorkerRequest) {
    if (!this.worker) {
      this.worker = new Worker(new URL("./kokoro.worker.ts", import.meta.url), { type: "module" });
      this.worker.onmessage = ({ data }: MessageEvent<WorkerResponse>) => this.receive(data);
      this.worker.onerror = (event) => this.fail(event.message || "worker");
    }
    this.worker.postMessage(message);
  }

  private fail(message: string) {
    this.stop();
    this.error = message;
    this.status = "error";
    this.onReady?.(false);
    this.onReady = undefined;
    this.current?.resolve(false);
    this.current = undefined;
    this.chunks = [];
    for (const request of this.queue) request.resolve(false);
    this.queue = [];
    this.worker?.terminate();
    this.worker = undefined;
  }

  private receive(message: WorkerResponse) {
    switch (message.type) {
      case "progress": {
        this.files.set(message.file, { loaded: message.loaded, total: message.total });
        let loaded = 0;
        let total = 0;
        for (const file of this.files.values()) {
          loaded += file.loaded;
          total += file.total;
        }
        this.progress = total ? loaded / total : 0;
        break;
      }
      case "ready":
        this.status = "ready";
        this.backend = message.backend;
        this.progress = 1;
        this.onReady?.(true);
        this.onReady = undefined;
        break;
      case "chunk":
        if (message.id !== this.current?.id || this.current.cancelled) return;
        this.processing = false;
        this.chunks.push({ samples: message.samples, sampleRate: message.sampleRate });
        void this.play(message);
        break;
      case "done":
        if (message.id !== this.current?.id) return;
        this.finish(!this.current.cancelled);
        break;
      case "error":
        if (message.id === undefined) this.fail(message.message);
        else if (message.id === this.current?.id) {
          this.error = message.message;
          this.stop();
          this.finish(false);
        }
        break;
    }
  }

  private finish(ok: boolean) {
    const request = this.current;
    if (!request) return;
    this.processing = false;
    if (ok && request.text.length <= cacheableLength && this.chunks.length) {
      this.cache.delete(request.key);
      this.cache.set(request.key, this.chunks);
      if (this.cache.size > cacheSize) this.cache.delete(this.cache.keys().next().value!);
    }
    this.current = undefined;
    this.chunks = [];
    request.resolve(ok);
    void this.next();
  }

  private play(chunk: Chunk) {
    this.speaking = true;
    const generation = this.generation;
    this.playChain = this.playChain.then(async () => {
      if (generation !== this.generation) return;
      try {
        await this.schedule(chunk, generation);
      } catch (error) {
        if (generation !== this.generation) return;
        this.error = error instanceof Error ? error.message : String(error);
        this.stop();
        this.current?.resolve(false);
        this.current = undefined;
        this.chunks = [];
      }
    });
    return this.playChain;
  }

  private async schedule({ samples, sampleRate }: Chunk, generation: number) {
    const playback = await playSpeech(samples, sampleRate, this.playhead);
    // Audio initialization can finish after Stop; do not resurrect a player from the old request.
    if (generation !== this.generation) {
      playback.stop();
      return;
    }
    this.playhead = playback.end;
    this.playing.push(playback);
    setTimeout(() => {
      this.playing = this.playing.filter((entry) => entry !== playback);
      if (!this.playing.length && !this.current && !this.queue.length) this.speaking = false;
    }, Math.max(0, (playback.end - audioNow()) * 1000) + 50);
  }

  private async next() {
    if (this.current) return;
    const request = this.queue.shift();
    if (!request) return;
    const cached = request.clip ?? this.cache.get(request.key);
    if (cached) {
      const generation = this.generation;
      for (const chunk of cached) {
        if (generation !== this.generation) break;
        await this.play(chunk);
      }
      request.resolve(generation === this.generation);
      void this.next();
      return;
    }
    this.current = request;
    this.chunks = [];
    this.processing = true;
    try {
      this.post({ type: "speak", id: request.id, text: request.text, voice: request.voice, speed: request.speed });
    } catch (error) {
      this.fail(error instanceof Error ? error.message : String(error));
    }
  }
}

export const speech = new SpeechEngine();

setSoundSpeaker((sound, phrase) => speech.announce(sound, phrase));

/** Whether Kokoro could be needed without the user asking, so the model is worth loading at startup. */
function announcesAutomatically() {
  const { enabled, readPokes } = speech.settings;
  if (!enabled) return false;
  if (readPokes) return true;
  const settings = readSoundSettings();
  const customCues = readCustomSounds();
  return sounds.some((sound) => sourceFor(settings, customCues, sound) === "speech"
    && !settings.disabled.includes(sound) && speech.needsLiveSpeech(sound, settings.speechPhrases[sound]));
}

/** Loads the cached model in the background once the app is idle, so the first announcement isn't late. */
export function warmUpSpeech() {
  if (!announcesAutomatically()) return;
  const start = () => void speech.load();
  if (typeof requestIdleCallback === "function") requestIdleCallback(start, { timeout: 10_000 });
  else setTimeout(start, 3000);
}
