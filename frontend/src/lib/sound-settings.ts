import { sounds, type Sound } from "./custom-sounds";

/**
 * Per-device choices for the app's sounds:
 * - `speech` says what happened: a pre-recorded line in Kokoro's Heart voice, or, while speech is on and the
 *   phrase, voice or speed has been changed, that phrase generated on this device.
 * - `builtIn` plays the app's own Tone.js cue.
 * - `tone` plays the user's custom Tone.js cue, or the built-in one until they save a cue.
 * - `file` plays an uploaded audio file, or the built-in cue until they choose one.
 */
export const soundSources = ["speech", "builtIn", "tone", "file"] as const;
export type SoundSource = typeof soundSources[number];

export interface SoundSettings {
  /** Master volume for every app sound, in percent. Above 100 makes sounds louder than the default. */
  volume: number;
  /** Sounds turned off on this device. Pokes, mentions and direct messages use their notification settings instead. */
  disabled: Sound[];
  sources: Partial<Record<Sound, SoundSource>>;
  /** Optional spoken text per event. Missing or blank phrases use the built-in event phrase. */
  speechPhrases: Partial<Record<Sound, string>>;
}

export const volumeRange = { min: 0, max: 200, default: 100 } as const;
export const maxSpeechPhraseLength = 160;

export function defaultSoundSettings(): SoundSettings {
  return { volume: volumeRange.default, disabled: [], sources: {}, speechPhrases: {} };
}

const storageKey = "korero:sound-settings";

const isSound = (value: unknown): value is Sound => (sounds as readonly unknown[]).includes(value);

export function readSoundSettings(storage: Pick<Storage, "getItem"> = localStorage): SoundSettings {
  try {
    const saved = JSON.parse(storage.getItem(storageKey) ?? "null") as Record<string, unknown> | null;
    if (!saved || typeof saved !== "object") return defaultSoundSettings();
    const volume = typeof saved.volume === "number" && Number.isFinite(saved.volume)
      ? Math.min(volumeRange.max, Math.max(volumeRange.min, Math.round(saved.volume)))
      : volumeRange.default;
    const disabled = Array.isArray(saved.disabled) ? [...new Set(saved.disabled.filter(isSound))] : [];
    const sources: SoundSettings["sources"] = {};
    if (saved.sources && typeof saved.sources === "object") {
      for (const [sound, source] of Object.entries(saved.sources)) {
        if (isSound(sound) && (soundSources as readonly unknown[]).includes(source)) sources[sound] = source as SoundSource;
      }
    }
    const speechPhrases: SoundSettings["speechPhrases"] = {};
    if (saved.speechPhrases && typeof saved.speechPhrases === "object") {
      for (const [sound, phrase] of Object.entries(saved.speechPhrases)) {
        if (isSound(sound) && typeof phrase === "string") speechPhrases[sound] = phrase.slice(0, maxSpeechPhraseLength);
      }
    }
    return { volume, disabled, sources, speechPhrases };
  } catch {
    return defaultSoundSettings();
  }
}

export function saveSoundSettings(value: SoundSettings, storage: Pick<Storage, "setItem"> = localStorage) {
  try {
    storage.setItem(storageKey, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}

/** Sounds that keep a tone unless the user chooses otherwise: chat traffic is too frequent to announce aloud. */
export const toneByDefault: readonly Sound[] = ["message", "directMessage"];

/** Custom cues saved before sounds had a source choice keep playing; otherwise sounds are spoken by default. */
export function sourceFor(settings: SoundSettings, customCues: Partial<Record<Sound, string>>, sound: Sound): SoundSource {
  return settings.sources[sound] ?? (customCues[sound] ? "tone" : toneByDefault.includes(sound) ? "builtIn" : "speech");
}

/**
 * The device-wide sound style: `spoken` when every sound that is spoken by default is spoken (channel messages and
 * direct messages may be either), `tones` when nothing is spoken or plays a file, otherwise `mixed`.
 */
export type SoundStyle = "spoken" | "tones" | "mixed";

export function soundStyle(settings: SoundSettings, customCues: Partial<Record<Sound, string>>): SoundStyle {
  const source = (sound: Sound) => sourceFor(settings, customCues, sound);
  if (sounds.every((sound) => toneByDefault.includes(sound) || source(sound) === "speech")) return "spoken";
  if (sounds.every((sound) => source(sound) === "builtIn" || source(sound) === "tone")) return "tones";
  return "mixed";
}

/**
 * Sources for switching every sound to `style`. Spoken leaves channel and direct messages as they are; tones keep
 * each saved custom cue and otherwise use the built-in cue.
 */
export function sourcesForStyle(settings: SoundSettings, customCues: Partial<Record<Sound, string>>, style: Exclude<SoundStyle, "mixed">) {
  const sources: SoundSettings["sources"] = { ...settings.sources };
  for (const sound of sounds) {
    if (style === "tones") sources[sound] = customCues[sound] ? "tone" : "builtIn";
    else if (!toneByDefault.includes(sound)) sources[sound] = "speech";
  }
  return sources;
}

/** Audio files are capped so a stray upload can't fill device storage or play for minutes. */
export const fileLimits = { bytes: 2 * 1024 * 1024, seconds: 10 } as const;
