import { gameGain, type GameAudioSettings } from "./settings";
import type { GameSounds, SoundBank, SoundKit } from "./types";

/**
 * Game audio routing:
 *
 *   game sound recipes -> per-activity bus (its own instruments) -> shared game master gain -> local output
 *
 * The master gain is the only thing the game volume preference changes. Nothing here touches Tone's global
 * destination volume, the app's UI sounds, voice playback or the microphone, and the output never feeds any
 * capture or WebRTC path, so game sounds stay on this device.
 */

/** One activity's instruments, connected to the master. */
export interface Voices extends SoundKit {
  /** Silences every sounding note at once. */
  releaseAll(): void;
  dispose(): void;
}

export interface Master {
  setGain(gain: number): void;
  dispose(): void;
}

/** The audio library behind the engine; Tone.js in the app, a fake in tests. */
export interface AudioBackend {
  /** Resumes the audio context; must be called from a user gesture the first time. */
  start(): Promise<void>;
  running(): boolean;
  createMaster(gain: number): Promise<Master>;
  createVoices(master: Master): Voices;
}

/** Keeps a burst of game events from turning into a burst of sound. */
export class SoundGate {
  private readonly last = new Map<string, number>();
  private recent: number[] = [];

  constructor(private readonly clock: () => number = () => performance.now(), private readonly perSoundMs = 45,
    private readonly windowMs = 500, private readonly perWindow = 10) {}

  allow(sound: string) {
    const now = this.clock();
    if (now - (this.last.get(sound) ?? -Infinity) < this.perSoundMs) return false;
    this.recent = this.recent.filter((time) => now - time < this.windowMs);
    if (this.recent.length >= this.perWindow) return false;
    this.recent.push(now);
    this.last.set(sound, now);
    return true;
  }
}

/** The shared game audio service: one master gain, created on first use, and a bus for each open activity. */
export class GameAudio {
  private master: Promise<Master | null> | undefined;
  private settings: GameAudioSettings;
  private readonly buses = new Set<GameAudioBus>();

  constructor(private readonly backend: () => Promise<AudioBackend>, settings: GameAudioSettings) {
    this.settings = settings;
  }

  /** Starts audio from a user gesture. Failure leaves games silent but playable. */
  unlock() {
    void this.backend().then((backend) => backend.start()).catch(() => {});
  }

  /** Applies the game volume preference with a short ramp, without restarting anything. */
  setSettings(settings: GameAudioSettings) {
    this.settings = settings;
    void this.master?.then((master) => master?.setGain(gameGain(settings))).catch(() => {});
  }

  /** Sounds for one activity. Dispose it when the activity's view closes. */
  createBus(bank: SoundBank) {
    const bus = new GameAudioBus(bank, () => this.voices(), () => this.buses.delete(bus));
    this.buses.add(bus);
    return bus;
  }

  get activeBuses() { return this.buses.size; }

  private async voices() {
    const backend = await this.backend();
    if (!backend.running()) return null;
    this.master ??= backend.createMaster(gameGain(this.settings)).catch(() => {
      this.master = undefined;
      return null;
    });
    const master = await this.master;
    return master ? { backend, master } : null;
  }
}

/** One activity's sounds. Instruments are created on the first sound and disposed with the bus. */
export class GameAudioBus implements GameSounds {
  private voices: Promise<Voices | null> | undefined;
  private disposed = false;
  private readonly gate = new SoundGate();

  constructor(private readonly bank: SoundBank, private readonly connect: () => Promise<{ backend: AudioBackend; master: Master } | null>,
    private readonly forget: () => void) {}

  play(sound: string) {
    const recipe = this.bank[sound];
    if (this.disposed || !recipe || !this.gate.allow(sound)) return;
    void this.instruments().then((voices) => {
      if (voices && !this.disposed) recipe(voices);
    }).catch(() => {});
  }

  stopAll() {
    void this.voices?.then((voices) => voices?.releaseAll()).catch(() => {});
  }

  dispose() {
    if (this.disposed) return;
    this.disposed = true;
    this.forget();
    void this.voices?.then((voices) => voices?.dispose()).catch(() => {});
  }

  private instruments() {
    this.voices ??= this.connect().then((connection) => {
      if (!connection) {
        // Audio is not running yet; try again on the next sound.
        this.voices = undefined;
        return null;
      }
      return connection.backend.createVoices(connection.master);
    }).catch(() => {
      this.voices = undefined;
      return null;
    });
    return this.voices;
  }
}
