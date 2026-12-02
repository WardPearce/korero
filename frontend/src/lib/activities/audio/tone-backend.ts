import * as Tone from "tone";
import { GameAudio, type AudioBackend, type Master, type Voices } from "./engine";
import { gameAudioPreferences } from "./preferences.svelte";

/** Voices per instrument; enough for overlapping moves, few enough that a flood of events cannot pile up notes. */
const polyphony = 6;

class ToneMaster implements Master {
  constructor(readonly gain: Tone.Gain, private readonly limiter: Tone.Limiter) {}
  setGain(gain: number) { this.gain.gain.rampTo(gain, 0.06); }
  dispose() { this.gain.dispose(); this.limiter.dispose(); }
}

/** Game sounds use Tone's shared audio context, so no extra context is created per game or per sound. */
const toneBackend: AudioBackend = {
  start: () => Tone.start(),
  running: () => Tone.getContext().state === "running",
  async createMaster(gain) {
    // A gentle limiter keeps stacked game sounds from clipping. It feeds Tone's destination, whose volume stays untouched.
    const limiter = new Tone.Limiter(-3).toDestination();
    return new ToneMaster(new Tone.Gain(gain).connect(limiter), limiter);
  },
  createVoices(master) {
    const output = new Tone.Gain(0.8).connect((master as ToneMaster).gain);
    const soften = new Tone.Filter({ type: "lowpass", frequency: 6000, rolloff: -12 }).connect(output);
    const tone = new Tone.PolySynth(Tone.Synth, { oscillator: { type: "triangle" }, envelope: { attack: 0.003, decay: 0.1, sustain: 0, release: 0.08 },
      volume: -8 }).connect(soften);
    const bell = new Tone.PolySynth(Tone.FMSynth, { harmonicity: 3.01, modulationIndex: 1.4, envelope: { attack: 0.002, decay: 0.4, sustain: 0, release: 0.4 },
      modulationEnvelope: { attack: 0.002, decay: 0.15, sustain: 0, release: 0.2 }, volume: -12 }).connect(soften);
    const wood = new Tone.PolySynth(Tone.MembraneSynth, { pitchDecay: 0.012, octaves: 2.5,
      envelope: { attack: 0.001, decay: 0.09, sustain: 0, release: 0.03 }, volume: -6 }).connect(soften);
    const noiseFilter = new Tone.Filter({ type: "bandpass", frequency: 2400, Q: 2 }).connect(output);
    const noise = new Tone.NoiseSynth({ noise: { type: "white" }, envelope: { attack: 0.002, decay: 0.05, sustain: 0, release: 0.02 },
      volume: -14 }).connect(noiseFilter);
    for (const synth of [tone, bell, wood]) synth.maxPolyphony = polyphony;
    const nodes = [tone, bell, wood, noise, noiseFilter, soften, output];
    const at = (offset = 0) => Tone.now() + 0.01 + offset;
    const voices: Voices = {
      tone: (note, duration, offset, velocity = 0.6) => { tone.triggerAttackRelease(note, duration, at(offset), velocity); },
      bell: (note, duration, offset, velocity = 0.6) => { bell.triggerAttackRelease(note, duration, at(offset), velocity); },
      wood: (note, duration, offset, velocity = 0.6) => { wood.triggerAttackRelease(note, duration, at(offset), velocity); },
      noise: (duration, offset, { frequency = 2400, sweepTo, q = 2, velocity = 0.5 } = {}) => {
        const start = at(offset);
        noiseFilter.Q.setValueAtTime(q, start);
        noiseFilter.frequency.setValueAtTime(frequency, start);
        if (sweepTo) noiseFilter.frequency.exponentialRampToValueAtTime(sweepTo, start + duration);
        // A monophonic noise voice retriggers rather than stacking.
        noise.triggerAttackRelease(duration, start, velocity);
      },
      releaseAll() {
        for (const synth of [tone, bell, wood]) synth.releaseAll();
        noise.triggerRelease();
      },
      dispose() {
        for (const node of nodes) node.dispose();
      },
    };
    return voices;
  },
};

/** The app's game audio service. */
export const gameAudio = new GameAudio(async () => toneBackend, gameAudioPreferences.settings);
gameAudioPreferences.watch((settings) => gameAudio.setSettings(settings));
