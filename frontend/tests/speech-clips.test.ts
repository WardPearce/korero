import { describe, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { sounds } from "../src/lib/custom-sounds";
import en from "../src/lib/i18n/locales/en.json";
import manifest from "../src/lib/speech/clips/manifest.json";

const clips = join(import.meta.dir, "../src/lib/speech/clips");

describe("pre-recorded speech clips", () => {
  test("every sound has a clip", () => {
    expect(sounds.filter((sound) => !existsSync(join(clips, `${sound}.mp3`)))).toEqual([]);
  });

  test("were recorded from the current event text (run scripts/generate-speech-clips.mjs after changing it)", () => {
    expect(manifest.lines).toEqual(en.speech.events);
  });
});
