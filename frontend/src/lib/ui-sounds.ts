import * as Tone from "tone";
import { parseCue, readCustomSounds, type BuiltInInstrument, type Cue, type Sound } from "./custom-sounds";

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
  cameraStart: { notes: [["bell", "D5", 0, 0.2, 0.4], ["bell", "A5", 0.08, 0.35, 0.45]] },
  cameraStop: { notes: [["bell", "A5", 0, 0.2, 0.4], ["bell", "D5", 0.08, 0.35, 0.4]] },
};

type Voices = {
  instruments: Record<Instrument, Tone.PolySynth>;
  swish: Tone.NoiseSynth;
  swishFilter: Tone.Filter;
  /** Where a custom cue's own synths connect, so they share the built-in filter, reverb and limiter. */
  input: Tone.Filter;
};

/** The built-in cue, for the custom sound editor to start from. */
export function defaultCue(sound: Sound): Cue {
  return structuredClone(cues[sound]);
}

let custom: Partial<Record<Sound, Cue>> | undefined;

/** Replaces the custom cues in use; `sources` is the saved JSON per sound. */
export function setCustomSounds(sources: Partial<Record<Sound, string>>) {
  custom = {};
  for (const [sound, source] of Object.entries(sources) as [Sound, string][]) {
    const parsed = parseCue(source);
    if (parsed.ok) custom[sound] = parsed.cue;
  }
}

function cueFor(sound: Sound) {
  if (!custom) {
    try {
      setCustomSounds(readCustomSounds());
    } catch {
      custom = {};
    }
  }
  return custom![sound] ?? cues[sound];
}

/** Repeats of one cue inside this window (e.g. several streams appearing at once) play only once. */
const repeatWindowMs = 90;
const lastPlayed = new Map<Sound, number>();
let voicesReady: Promise<Voices> | undefined;

async function createVoices(): Promise<Voices> {
  await Tone.start();
  const output = new Tone.Gain(0.55).toDestination();
  const limiter = new Tone.Limiter(-8).connect(output);
  const reverb = new Tone.Reverb({ decay: 0.9, preDelay: 0.012, wet: 0.16 }).connect(limiter);
  const tone = new Tone.Filter({ type: "lowpass", frequency: 5200, rolloff: -12 }).connect(reverb);
  await reverb.ready;

  const instruments: Record<Instrument, Tone.PolySynth> = {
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

  return { instruments, swish, swishFilter, input: tone };
}

function loadVoices() {
  voicesReady ??= createVoices().catch((error) => {
    voicesReady = undefined;
    throw error;
  });
  return voicesReady;
}

/** How long a cue's own synths live after its last note ends, so their release tails can finish. */
const customTailSeconds = 2.5;

function schedule(cue: Cue, { instruments, swish, swishFilter, input }: Voices) {
  const start = Tone.now() + 0.01;
  const extra: Record<string, Tone.PolySynth> = {};
  try {
    for (const [name, { synth, options }] of Object.entries(cue.instruments ?? {})) {
      // `synth` is checked against a fixed list of Tone's monophonic synths by `parseCue`.
      const Voice = Tone[synth] as unknown as typeof Tone.Synth;
      const poly = new Tone.PolySynth(Voice, options as Partial<Tone.SynthOptions> | undefined);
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

/** Plays `cue` straight away, for the custom sound editor. Resolves false if Tone rejects it. */
export async function previewCue(cue: Cue) {
  try {
    schedule(cue, await loadVoices());
    return true;
  } catch {
    return false;
  }
}

/** Plays a short synthesized UI cue; Tone's audio context starts on the user's gesture. */
export function playUiSound(sound: Sound) {
  const now = performance.now();
  if (now - (lastPlayed.get(sound) ?? -Infinity) < repeatWindowMs) return;
  lastPlayed.set(sound, now);

  try {
    const cue = cueFor(sound);
    void loadVoices().then((voices) => {
      try {
        schedule(cue, voices);
      } catch {
        // A custom cue Tone rejects falls back to the built-in one.
        if (cue !== cues[sound]) schedule(cues[sound], voices);
      }
    }).catch(() => {});
  } catch {
    // Audio cues are optional and must never interrupt an app action.
  }
}
