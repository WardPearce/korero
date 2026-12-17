import { formatTimestamp } from "#lib/chat/chat-timestamps";
import { readCustomSounds, sounds, type Sound } from "#lib/custom-sounds";
import { t } from "#lib/i18n";
import { readSoundSettings, sourceFor } from "#lib/sound-settings";
import { audioNow, decodeSoundFile, playSpeech, setSoundSpeaker, type SpeechPlayback } from "#lib/ui-sounds";
import { cancelSpeech, nativeSpeechAvailable, prepareSpeech, releaseSpeech, speakNative } from "./native-speech";
import { clipSpeed, clipUrl, clipVoice } from "./speech-clips";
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

const message = (error: unknown) => error instanceof Error ? error.message : String(error);

/**
 * Speaks text on this device with Kokoro, run by the native app's Sherpa-ONNX worker. Turning speech on downloads
 * the model into the app's data folder once; later launches load it from there. Requests play one after another.
 */
class SpeechEngine {
  /** Whether this build can generate speech. Pre-recorded announcements play everywhere. */
  readonly available = nativeSpeechAvailable();
  settings = $state.raw<SpeechSettings>(readSpeechSettings());
  /** False when the last settings change could not be stored. */
  saved = $state(true);
  status = $state<SpeechStatus>("idle");
  /** Download progress from 0 to 1 while the model is fetched for the first time. */
  progress = $state(0);
  error = $state("");
  /** True while waiting for the first generated sentence. */
  processing = $state(false);
  speaking = $state(false);

  private loading?: Promise<boolean>;
  /** The voice the loaded model was prepared for; another voice may need another model. */
  private preparedVoice?: string;
  private sampleRate = 24000;
  private queue: Request[] = [];
  private current?: Request;
  private chunks: Chunk[] = [];
  private playing: SpeechPlayback[] = [];
  private playhead = 0;
  /** Chunks play strictly in order, even while the audio graph is still starting. */
  private playChain = Promise.resolve();
  /** Bumped by `stop` and `shutdown`, so chunks and loads from before them are ignored. */
  private generation = 0;
  private nextId = 1;
  private cache = new Map<string, Chunk[]>();
  /** Decoded pre-recorded clips, loaded on first use. */
  private clips = new Map<Sound, Promise<Chunk | undefined>>();

  /** Speech is turned on and this build can generate it. */
  get on() {
    return this.available && this.settings.enabled;
  }

  update(changes: Partial<SpeechSettings>) {
    this.settings = { ...this.settings, ...changes };
    this.saved = saveSpeechSettings(this.settings);
    if (changes.voice || changes.speed) this.cache.clear();
    if (changes.enabled === false) this.shutdown();
    else if (changes.enabled === true) void this.load();
  }

  /** Downloads the model on first use and loads it. Resolves false if speech is off or can't start. */
  load(): Promise<boolean> {
    if (!this.on) return Promise.resolve(false);
    const { voice } = this.settings;
    if (this.status === "ready" && this.preparedVoice === voice) return Promise.resolve(true);
    if (!this.loading) {
      const loading = this.prepare(voice).finally(() => { if (this.loading === loading) this.loading = undefined; });
      this.loading = loading;
    }
    return this.loading;
  }

  private async prepare(voice: string) {
    const generation = this.generation;
    this.status = "loading";
    this.error = "";
    this.progress = 0;
    try {
      const { sampleRate } = await prepareSpeech(voice, (loaded, total) => {
        if (generation === this.generation) this.progress = total ? loaded / total : 0;
      });
      if (generation !== this.generation || !this.on) return false;
      this.sampleRate = sampleRate;
      this.preparedVoice = voice;
      this.status = "ready";
      this.progress = 1;
      return true;
    } catch (error) {
      if (generation === this.generation) this.fail(message(error));
      return false;
    }
  }

  /** Reads `text` aloud after anything already queued. Resolves true once it has all been generated. */
  async speak(text: string): Promise<boolean> {
    const spoken = text.trim();
    if (!this.on || !spoken) return false;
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
    const { voice, speed } = this.settings;
    if (!this.on) return false;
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
      if (!this.current.clip) void cancelSpeech(this.current.id).catch(() => {});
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
    this.chunks = [];
    this.loading = undefined;
    this.status = "idle";
    this.progress = 0;
    this.error = "";
    this.preparedVoice = undefined;
    this.cache.clear();
    if (this.available) void releaseSpeech().catch(() => {});
  }

  private fail(reason: string) {
    this.stop();
    this.error = reason;
    this.status = "error";
    this.preparedVoice = undefined;
    this.current?.resolve(false);
    this.current = undefined;
    this.chunks = [];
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

  private play(chunk: Chunk, gain: number) {
    this.speaking = true;
    const generation = this.generation;
    this.playChain = this.playChain.then(async () => {
      if (generation !== this.generation) return;
      try {
        await this.schedule(chunk, gain, generation);
      } catch (error) {
        if (generation !== this.generation) return;
        this.error = message(error);
        this.stop();
        this.current?.resolve(false);
        this.current = undefined;
        this.chunks = [];
      }
    });
    return this.playChain;
  }

  private async schedule({ samples, sampleRate }: Chunk, gain: number, generation: number) {
    const playback = await playSpeech(samples, sampleRate, this.playhead, gain);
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

  /** Generated speech follows the speech volume; recorded announcements keep the sound volume they share with cues. */
  private gainFor(request: Request) {
    return request.clip ? 1 : this.settings.volume / 100;
  }

  private async next() {
    if (this.current) return;
    const request = this.queue.shift();
    if (!request) return;
    const gain = this.gainFor(request);
    const cached = request.clip ?? this.cache.get(request.key);
    if (cached) {
      const generation = this.generation;
      for (const chunk of cached) {
        if (generation !== this.generation) break;
        await this.play(chunk, gain);
      }
      request.resolve(generation === this.generation);
      void this.next();
      return;
    }
    this.current = request;
    this.chunks = [];
    this.processing = true;
    const sampleRate = this.sampleRate;
    try {
      const complete = await speakNative(request.id, request.text, request.voice, request.speed, (samples) => {
        if (this.current !== request || request.cancelled) return;
        this.processing = false;
        const chunk = { samples, sampleRate };
        this.chunks.push(chunk);
        void this.play(chunk, gain);
      });
      if (this.current === request) this.finish(complete && !request.cancelled);
    } catch (error) {
      if (this.current !== request) return;
      this.error = message(error);
      this.stop();
      this.finish(false);
    }
  }
}

export const speech = new SpeechEngine();

setSoundSpeaker((sound, phrase) => speech.announce(sound, phrase));

/** Whether Kokoro could be needed without the user asking, so the model is worth loading at startup. */
function announcesAutomatically() {
  if (!speech.on) return false;
  if (speech.settings.readPokes) return true;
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
