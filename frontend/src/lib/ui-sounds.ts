import type * as ToneTypes from "tone";
import { parseCue, readCustomSounds, type BuiltInInstrument, type Cue, type Sound } from "./custom-sounds";
import { getSoundFile } from "./preferences";
import { defaultSoundSettings, fileLimits, readSoundSettings, sourceFor, type SoundSettings } from "./sound-settings";

export type { Sound };

/**
 * Each cue is a short phrase rather than a single glide, so families of sounds stay recognisable:
 * - bell: soft FM chime for things other people do (messages, pokes, camera).
 * - pluck: dry, clicky triangle for your own toggles (mute, deafen).
 * - pad: warm detuned sine for session state (connect, AFK).
 * - knock: a pitched thump that asks for attention.
 * Turning something on rises and turning it off falls; everything sits in C major so overlapping cues stay consonant.
 */
type Instrument = BuiltInInstrument;

const cues: Record<Sound, Cue> = {
  connect: { notes: [["pad", "C4", 0, 0.5, 0.5], ["bell", "C5", 0, 0.3, 0.45], ["bell", "E5", 0.08, 0.3, 0.45], ["bell", "G5", 0.16, 0.45, 0.5]] },
  disconnect: { notes: [["bell", "G5", 0, 0.25, 0.4], ["bell", "E5", 0.08, 0.25, 0.4], ["bell", "C5", 0.16, 0.4, 0.4], ["pad", "C4", 0.16, 0.45, 0.4]] },
  // Leaving a channel plays `disconnect`; joining mirrors it: the pad lands first, then the bells climb back up.
  channel: { notes: [["pad", "C4", 0, 0.45, 0.4], ["bell", "C5", 0, 0.25, 0.4], ["bell", "E5", 0.08, 0.25, 0.4], ["bell", "G5", 0.16, 0.4, 0.4]] },
  // Someone else joining your channel: a softer, shorter echo of `channel`, mirroring `memberLeft`.
  memberJoined: { notes: [["pad", "C4", 0, 0.35, 0.25], ["bell", "C5", 0, 0.2, 0.3], ["bell", "G5", 0.09, 0.35, 0.3]] },
  // Someone else leaving your channel: a softer, shorter echo of `disconnect`.
  memberLeft: { notes: [["bell", "G5", 0, 0.2, 0.3], ["bell", "C5", 0.09, 0.35, 0.3], ["pad", "C4", 0.09, 0.35, 0.25]] },
  mute: { notes: [["pluck", "A4", 0, 0.07, 0.6], ["pluck", "E4", 0.07, 0.1, 0.55]] },
  unmute: { notes: [["pluck", "E4", 0, 0.07, 0.55], ["pluck", "A4", 0.07, 0.1, 0.6]] },
  deafen: { notes: [["pluck", "D4", 0, 0.08, 0.6], ["pluck", "A3", 0.08, 0.14, 0.6], ["pad", "A2", 0.08, 0.25, 0.35]] },
  undeafen: { notes: [["pad", "A2", 0, 0.2, 0.3], ["pluck", "A3", 0, 0.08, 0.6], ["pluck", "D4", 0.08, 0.14, 0.6]] },
  message: { notes: [["bell", "A5", 0, 0.12, 0.3], ["bell", "E6", 0.06, 0.22, 0.25]] },
  directMessage: { notes: [["bell", "E5", 0, 0.18, 0.5], ["bell", "G5", 0.09, 0.18, 0.5], ["bell", "C6", 0.18, 0.5, 0.55]] },
  mention: { notes: [["bell", "C6", 0, 0.14, 0.45], ["bell", "G6", 0.08, 0.14, 0.4], ["bell", "C6", 0.2, 0.3, 0.35]] },
  poke: { notes: [["knock", "G2", 0, 0.12, 0.8], ["knock", "G2", 0.13, 0.12, 0.65], ["bell", "G6", 0.26, 0.35, 0.4], ["bell", "D6", 0.26, 0.35, 0.3]] },
  afk: { notes: [["bell", "E5", 0, 0.3, 0.4], ["pad", "E4", 0, 0.35, 0.45], ["bell", "C5", 0.2, 0.3, 0.35], ["pad", "C4", 0.2, 0.35, 0.4],
    ["bell", "G4", 0.4, 0.5, 0.3], ["pad", "G3", 0.4, 0.6, 0.35]] },
  back: { notes: [["pad", "G3", 0, 0.3, 0.35], ["pad", "C4", 0.15, 0.3, 0.4], ["bell", "E5", 0.3, 0.4, 0.4]] },
  screenShareStart: { swish: "up", notes: [["pluck", "G4", 0.05, 0.08, 0.45], ["pluck", "C5", 0.12, 0.08, 0.5], ["bell", "G5", 0.19, 0.35, 0.45]] },
  screenShareStop: { swish: "down", notes: [["bell", "G5", 0, 0.2, 0.35], ["pluck", "C5", 0.08, 0.08, 0.45], ["pluck", "G4", 0.15, 0.12, 0.45]] },
  screenShareViewerJoined: { notes: [["pluck", "E5", 0, 0.08, 0.45], ["bell", "A5", 0.09, 0.24, 0.4]] },
  // Someone stops watching your stream: `screenShareViewerJoined` played downwards and a little softer.
  screenShareViewerLeft: { notes: [["bell", "A5", 0, 0.16, 0.35], ["pluck", "E5", 0.09, 0.12, 0.4]] },
  cameraStart: { notes: [["bell", "D5", 0, 0.2, 0.4], ["bell", "A5", 0.08, 0.35, 0.45]] },
  cameraStop: { notes: [["bell", "A5", 0, 0.2, 0.4], ["bell", "D5", 0.08, 0.35, 0.4]] },
  activityStart: { notes: [["bell", "C5", 0, 0.14, 0.4], ["bell", "G5", 0.08, 0.24, 0.45], ["bell", "C6", 0.2, 0.32, 0.4]] },
  activityEnd: { notes: [["bell", "C6", 0, 0.14, 0.4], ["bell", "G5", 0.08, 0.24, 0.45], ["bell", "C5", 0.2, 0.32, 0.4]] },
  /** Someone in your channel asked to talk and you can let them. */
  talkRequest: { notes: [["pluck", "E5", 0, 0.08, 0.5], ["bell", "B5", 0.08, 0.2, 0.4], ["bell", "E6", 0.18, 0.3, 0.35]] },
};

type Voices = {
  tone: typeof ToneTypes;
  instruments: Record<Instrument, ToneTypes.PolySynth>;
  swish: ToneTypes.NoiseSynth;
  swishFilter: ToneTypes.Filter;
  /** Where a custom cue's own synths connect, so they share the built-in filter, reverb and limiter. */
  input: ToneTypes.Filter;
  /** The master volume, which every sound and audio file passes through. */
  master: ToneTypes.Gain;
};

/** The built-in cue, for the custom sound editor to start from. */
export function defaultCue(sound: Sound): Cue {
  return structuredClone(cues[sound]);
}

let custom: Partial<Record<Sound, Cue>> | undefined;
let customSources: Partial<Record<Sound, string>> = {};
let settings: SoundSettings | undefined;

/** Replaces the custom cues in use; `sources` is the saved JSON per sound. */
export function setCustomSounds(sources: Partial<Record<Sound, string>>) {
  custom = {};
  customSources = sources;
  for (const [sound, source] of Object.entries(sources) as [Sound, string][]) {
    const parsed = parseCue(source);
    if (parsed.ok) custom[sound] = parsed.cue;
  }
}

function customCue(sound: Sound) {
  if (!custom) {
    try {
      setCustomSounds(readCustomSounds());
    } catch {
      custom = {};
    }
  }
  return custom![sound];
}

function currentSettings() {
  if (!settings) {
    try {
      settings = readSoundSettings();
    } catch {
      settings = defaultSoundSettings();
    }
  }
  return settings;
}

const gainFor = (volume: number) => Math.max(0, volume) / 100;

/** Replaces the volume, enabled sounds and sources in use. */
export function setSoundSettings(next: SoundSettings) {
  settings = next;
  void voicesReady?.then(({ master }) => { master.gain.rampTo(gainFor(next.volume), 0.03); }).catch(() => {});
}

/** Decoded audio files per sound, loaded on first use. */
const fileBuffers = new Map<Sound, Promise<AudioBuffer | undefined>>();

/** Drops the cached audio file for `sound` after it is replaced or removed. */
export function forgetSoundFile(sound: Sound) {
  fileBuffers.delete(sound);
}

/** Decodes an audio file; rejects if the browser can't play it. `data` is left intact. */
export async function decodeSoundFile(data: ArrayBuffer) {
  const Tone = await loadTone();
  return Tone.getContext().decodeAudioData(data.slice(0));
}

function fileBuffer(sound: Sound) {
  let buffer = fileBuffers.get(sound);
  if (!buffer) {
    buffer = getSoundFile(sound).then((file) => file && decodeSoundFile(file.data)).catch(() => undefined);
    fileBuffers.set(sound, buffer);
  }
  return buffer;
}

/** Repeats of one cue inside this window (e.g. several streams appearing at once) play only once. */
const repeatWindowMs = 90;
const lastPlayed = new Map<Sound, number>();
let voicesReady: Promise<Voices> | undefined;

let loadedTone: typeof ToneTypes | undefined;

async function loadTone() {
  return loadedTone ??= await import("tone");
}

async function createVoices(): Promise<Voices> {
  const Tone = await loadTone();
  await Tone.start();
  // The master volume can go above 1, so a last limiter keeps loud cues and files from clipping.
  const safety = new Tone.Limiter(-1).toDestination();
  const master = new Tone.Gain(gainFor(currentSettings().volume)).connect(safety);
  const output = new Tone.Gain(0.55).connect(master);
  const limiter = new Tone.Limiter(-8).connect(output);
  const reverb = new Tone.Reverb({ decay: 0.9, preDelay: 0.012, wet: 0.16 }).connect(limiter);
  const tone = new Tone.Filter({ type: "lowpass", frequency: 5200, rolloff: -12 }).connect(reverb);
  await reverb.ready;

  const instruments: Record<Instrument, ToneTypes.PolySynth> = {
    bell: new Tone.PolySynth(Tone.FMSynth, {
      harmonicity: 3.01,
      modulationIndex: 1.6,
      oscillator: { type: "sine" },
      modulation: { type: "sine" },
      envelope: { attack: 0.002, decay: 0.45, sustain: 0, release: 0.5 },
      modulationEnvelope: { attack: 0.002, decay: 0.18, sustain: 0, release: 0.2 },
      volume: -9,
    }).connect(tone),
    pluck: new Tone.PolySynth(Tone.Synth, {
      oscillator: { type: "triangle" },
      envelope: { attack: 0.003, decay: 0.12, sustain: 0, release: 0.1 },
      volume: -5,
    }).connect(tone),
    pad: new Tone.PolySynth(Tone.Synth, {
      oscillator: { type: "fatsine", count: 3, spread: 14 },
      envelope: { attack: 0.03, decay: 0.3, sustain: 0.35, release: 0.45 },
      volume: -12,
    }).connect(tone),
    knock: new Tone.PolySynth(Tone.MembraneSynth, {
      pitchDecay: 0.03,
      octaves: 3,
      envelope: { attack: 0.001, decay: 0.16, sustain: 0, release: 0.05 },
      volume: -4,
    }).connect(limiter),
  };

  const swishFilter = new Tone.Filter({ type: "bandpass", frequency: 1200, Q: 1.4 }).connect(tone);
  const swish = new Tone.NoiseSynth({
    noise: { type: "pink" },
    envelope: { attack: 0.06, decay: 0.16, sustain: 0, release: 0.06 },
    volume: -24,
  }).connect(swishFilter);

  return { tone: Tone, instruments, swish, swishFilter, input: tone, master };
}

function loadVoices() {
  voicesReady ??= createVoices().catch((error) => {
    voicesReady = undefined;
    throw error;
  });
  return voicesReady;
}

/**
 * Builds the synths ahead of the first cue. Only for the desktop app, where audio may start without a gesture: in a
 * browser, Tone's start would wait for one and release a backlog of stale cues when it came.
 *
 * Without this, the first cue pays for loading Tone, starting its audio context and rendering the reverb. On the
 * desktop that first cue is usually joining a voice channel, so all of that lands while the voice's own audio context
 * and microphone are opening, and the cue is lost; later joins find everything warm and play fine.
 */
export function warmUpUiSounds() {
  void loadVoices().catch(() => {});
}

/** How long a cue's own synths live after its last note ends, so their release tails can finish. */
const customTailSeconds = 2.5;

function schedule(cue: Cue, { tone: Tone, instruments, swish, swishFilter, input }: Voices) {
  const start = Tone.now() + 0.01;
  const extra: Record<string, ToneTypes.PolySynth> = {};
  try {
    for (const [name, { synth, options }] of Object.entries(cue.instruments ?? {})) {
      // `synth` is checked against a fixed list of Tone's monophonic synths by `parseCue`.
      const Voice = Tone[synth] as unknown as typeof Tone.Synth;
      const poly = new Tone.PolySynth(Voice, options as Partial<ToneTypes.SynthOptions> | undefined);
      poly.maxPolyphony = 16;
      extra[name] = poly.connect(input);
    }
    if (cue.swish) {
      const [from, to] = cue.swish === "up" ? [500, 3200] : [3200, 500];
      swishFilter.frequency.setValueAtTime(from, start);
      swishFilter.frequency.exponentialRampToValueAtTime(to, start + 0.22);
      swish.triggerAttackRelease(0.16, start);
    }
    for (const [instrument, pitch, at, length, velocity] of cue.notes) {
      const voice = extra[instrument] ?? instruments[instrument as Instrument];
      voice.triggerAttackRelease(pitch, length, start + at, velocity);
    }
  } finally {
    const synths = Object.values(extra);
    if (synths.length) {
      const end = Math.max(0, ...cue.notes.map(([, , at, length]) => at + length));
      setTimeout(() => { for (const synth of synths) synth.dispose(); }, (end + customTailSeconds) * 1000);
    }
  }
}

function playBuffer(buffer: AudioBuffer, { tone: Tone, master }: Voices) {
  const player = new Tone.Player(buffer).connect(master);
  const seconds = Math.min(buffer.duration, fileLimits.seconds);
  player.start(Tone.now() + 0.01, 0, seconds);
  setTimeout(() => player.dispose(), (seconds + 0.5) * 1000);
}

/** Says a sound's event aloud; resolves false when neither its recorded line nor live speech can play, so the built-in cue plays instead. */
type SoundSpeaker = (sound: Sound, phrase?: string) => Promise<boolean>;
let speaker: SoundSpeaker | undefined;

/** Lets the speech engine announce sounds set to `speech` without this module loading it. */
export function setSoundSpeaker(next: SoundSpeaker) {
  speaker = next;
}

/** Plays whatever `sound` is set to on this device, falling back to the built-in cue when that can't play. */
async function play(sound: Sound, allowSpeech = true) {
  const configuredSource = sourceFor(currentSettings(), customSources, sound);
  const source = !allowSpeech && configuredSource === "speech" ? "builtIn" : configuredSource;
  if (allowSpeech && source === "speech" && await speaker?.(sound, currentSettings().speechPhrases[sound]).catch(() => false)) return;
  const voices = await loadVoices();
  if (source === "file") {
    const buffer = await fileBuffer(sound);
    if (buffer) {
      playBuffer(buffer, voices);
      return;
    }
  }
  const cue = source === "tone" ? customCue(sound) ?? cues[sound] : cues[sound];
  try {
    schedule(cue, voices);
  } catch {
    // A custom cue Tone rejects falls back to the built-in one.
    if (cue !== cues[sound]) schedule(cues[sound], voices);
  }
}

/** A scheduled piece of speech; `end` is when it finishes on Tone's clock. */
export interface SpeechPlayback { end: number; stop(): void }

/**
 * Plays generated speech through the master volume, starting at `at` on Tone's clock or as soon as possible,
 * so consecutive sentences can be queued back to back. `gain` scales it before the master volume.
 */
export async function playSpeech(samples: Float32Array, sampleRate: number, at = 0, gain = 1): Promise<SpeechPlayback> {
  const { tone: Tone, master } = await loadVoices();
  const buffer = Tone.getContext().createBuffer(1, samples.length, sampleRate);
  buffer.copyToChannel(samples as Float32Array<ArrayBuffer>, 0);
  const player = new Tone.Player(buffer).connect(master);
  player.volume.value = Tone.gainToDb(Math.max(0, gain));
  const start = Math.max(Tone.now() + 0.02, at);
  player.start(start);
  const end = start + buffer.duration;
  let disposed = false;
  const dispose = () => {
    if (disposed) return;
    disposed = true;
    player.dispose();
  };
  const timer = setTimeout(dispose, (end - Tone.now() + 0.5) * 1000);
  return {
    end,
    stop() {
      clearTimeout(timer);
      if (!disposed) player.stop();
      dispose();
    },
  };
}

/** Tone's current time, for queueing speech. */
export const audioNow = () => loadedTone?.now() ?? 0;

/** Plays `cue` straight away, for the custom sound editor. Resolves false if Tone rejects it. */
export async function previewCue(cue: Cue) {
  try {
    schedule(cue, await loadVoices());
    return true;
  } catch {
    return false;
  }
}

/** Plays `sound` as it is set up now, even if it is turned off. Resolves false if it couldn't play. */
export async function previewSound(sound: Sound) {
  try {
    await play(sound);
    return true;
  } catch {
    return false;
  }
}

/**
 * Plays a short UI cue unless the user turned it off; Tone's audio context starts on the user's gesture.
 * `allowSpeech: false` is used after a spoken alert fails, so its fallback cannot start the same speech again.
 */
export function playUiSound(sound: Sound, allowSpeech = true) {
  const now = performance.now();
  if (now - (lastPlayed.get(sound) ?? -Infinity) < repeatWindowMs) return;
  lastPlayed.set(sound, now);

  try {
    if (currentSettings().disabled.includes(sound)) return;
    // Audio cues are optional and must never interrupt an app action.
    void play(sound, allowSpeech).catch(() => {});
  } catch {
    // Same as above.
  }
}
