/**
 * Per-device text-to-speech choices. Speech runs Kokoro on this device; turning it on downloads the model
 * into the app's data folder once, so `enabled` doubles as consent to that download.
 */

/**
 * Kokoro's English voices. Ids match the native speech catalog (`src-tauri/src/speech/catalog.rs`).
 * `accent` names a label at `settings.speech.accents.<accent>`.
 */
export const speechVoices = [
  { id: "af_heart", name: "Heart", accent: "us" },
  { id: "af_bella", name: "Bella", accent: "us" },
  { id: "af_nicole", name: "Nicole", accent: "us" },
  { id: "af_sarah", name: "Sarah", accent: "us" },
  { id: "af_kore", name: "Kore", accent: "us" },
  { id: "af_aoede", name: "Aoede", accent: "us" },
  { id: "am_michael", name: "Michael", accent: "us" },
  { id: "am_fenrir", name: "Fenrir", accent: "us" },
  { id: "am_puck", name: "Puck", accent: "us" },
  { id: "bf_emma", name: "Emma", accent: "uk" },
  { id: "bf_isabella", name: "Isabella", accent: "uk" },
  { id: "bm_george", name: "George", accent: "uk" },
  { id: "bm_fable", name: "Fable", accent: "uk" },
] as const;
export type SpeechVoice = typeof speechVoices[number]["id"];

export const speedRange = { min: 0.5, max: 2, default: 1 } as const;
/** Generated speech's loudness in percent, before the master volume. */
export const volumeRange = { min: 0, max: 100, default: 100 } as const;

export interface SpeechSettings {
  /** Speech is on and its model may be downloaded and used. Off by default. */
  enabled: boolean;
  voice: SpeechVoice;
  /** Speaking rate; 1 is Kokoro's normal pace. */
  speed: number;
  /** Loudness of generated speech in percent. */
  volume: number;
  /** Speak who poked you and their message when a poke arrives. Off by default. */
  readPokes: boolean;
}

export function defaultSpeechSettings(): SpeechSettings {
  return { enabled: false, voice: "af_heart", speed: speedRange.default, volume: volumeRange.default, readPokes: false };
}

const storageKey = "korero:speech-settings";

const isVoice = (value: unknown): value is SpeechVoice => speechVoices.some((voice) => voice.id === value);

export function readSpeechSettings(storage: Pick<Storage, "getItem"> = localStorage): SpeechSettings {
  const defaults = defaultSpeechSettings();
  try {
    const saved = JSON.parse(storage.getItem(storageKey) ?? "null") as Record<string, unknown> | null;
    if (!saved || typeof saved !== "object") return defaults;
    const speed = typeof saved.speed === "number" && Number.isFinite(saved.speed)
      ? Math.min(speedRange.max, Math.max(speedRange.min, Math.round(saved.speed * 20) / 20))
      : defaults.speed;
    const volume = typeof saved.volume === "number" && Number.isFinite(saved.volume)
      ? Math.min(volumeRange.max, Math.max(volumeRange.min, Math.round(saved.volume)))
      : defaults.volume;
    return {
      enabled: saved.enabled === true,
      voice: isVoice(saved.voice) ? saved.voice : defaults.voice,
      speed,
      volume,
      readPokes: saved.readPokes === true,
    };
  } catch {
    return defaults;
  }
}

export function saveSpeechSettings(value: SpeechSettings, storage: Pick<Storage, "setItem"> = localStorage) {
  try {
    storage.setItem(storageKey, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}

/** Longest text read aloud at once, so a pasted wall of text can't hold the speaker for minutes. */
export const maxSpokenLength = 1200;

/**
 * Turns chat message text into something worth hearing: links become their site's name, timestamp tokens
 * become `formatTime`'s text, markdown symbols and runs of whitespace go, and long text is cut at a word.
 */
export function speakableText(text: string, formatTime: (unixSeconds: number) => string = (seconds) => new Date(seconds * 1000).toLocaleString()) {
  let spoken = text
    .replace(/<t:(-?\d{1,13})(?::[tTdDfFR])?>/g, (_, seconds: string) => formatTime(Number(seconds)))
    .replace(/\bhttps?:\/\/(?:www\.)?([^\s/?#]+)[^\s]*/gi, (_, host: string) => `link to ${host}`)
    .replace(/```[\s\S]*?```/g, " ")
    .replace(/[*_~`>#|]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  if (spoken.length > maxSpokenLength) {
    const cut = spoken.slice(0, maxSpokenLength);
    const space = cut.lastIndexOf(" ");
    spoken = `${space > maxSpokenLength / 2 ? cut.slice(0, space) : cut}…`;
  }
  return spoken;
}
