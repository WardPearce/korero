import type { Sound } from "#lib/custom-sounds";
import manifest from "./clips/manifest.json";

/**
 * Pre-recorded spoken lines for every sound, made by `scripts/generate-speech-clips.mjs` from the
 * `speech.events.*` text. They play without downloading the Kokoro model.
 */
const urls = import.meta.glob<string>("./clips/*.mp3", { query: "?url", import: "default", eager: true });

/** The voice and speed the clips were recorded with; other settings need live speech. */
export const clipVoice = manifest.voice;
export const clipSpeed = manifest.speed;

export function clipUrl(sound: Sound): string | undefined {
  return urls[`./clips/${sound}.mp3`];
}
