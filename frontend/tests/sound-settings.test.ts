import { describe, expect, test } from "bun:test";
import { defaultSoundSettings, maxSpeechPhraseLength, readSoundSettings, saveSoundSettings, sourceFor } from "../src/lib/sound-settings";

const storageWith = (value: unknown) => ({ getItem: () => (value === undefined ? null : JSON.stringify(value)) });

describe("sound settings", () => {
  test("default to full volume with every sound on", () => {
    expect(readSoundSettings(storageWith(undefined))).toEqual({ volume: 100, disabled: [], sources: {}, speechPhrases: {} });
    expect(readSoundSettings({ getItem: () => "{" })).toEqual(defaultSoundSettings());
  });

  test("round-trip through storage", () => {
    const items = new Map<string, string>();
    const storage = { getItem: (key: string) => items.get(key) ?? null, setItem: (key: string, value: string) => { items.set(key, value); } };
    const settings = {
      volume: 150,
      disabled: ["mute" as const],
      sources: { poke: "file" as const, message: "builtIn" as const, memberJoined: "speech" as const },
      speechPhrases: { memberJoined: "A friend has arrived", poke: "" },
    };
    expect(saveSoundSettings(settings, storage)).toBe(true);
    expect(readSoundSettings(storage)).toEqual(settings);
  });

  test("clamp the volume and drop unknown sounds and sources", () => {
    expect(readSoundSettings(storageWith({ volume: 900, disabled: ["mute", "nope", "mute"], sources: { poke: "wav", mention: "tone", nope: "file" } })))
      .toEqual({ volume: 200, disabled: ["mute"], sources: { mention: "tone" }, speechPhrases: {} });
    expect(readSoundSettings(storageWith({ volume: -5 })).volume).toBe(0);
    expect(readSoundSettings(storageWith({ volume: "loud" })).volume).toBe(100);
  });

  test("keeps custom and blank speech phrases, drops unknown events and caps their length", () => {
    const long = "x".repeat(maxSpeechPhraseLength + 50);
    expect(readSoundSettings(storageWith({ speechPhrases: { poke: "Custom poke", memberLeft: "", nope: "Unknown", mute: 42, message: long } })))
      .toEqual({ ...defaultSoundSettings(), speechPhrases: { poke: "Custom poke", memberLeft: "", message: "x".repeat(maxSpeechPhraseLength) } });
  });

  test("keep playing custom cues saved before sounds had a source", () => {
    const settings = defaultSoundSettings();
    expect(sourceFor(settings, { poke: "{}" }, "poke")).toBe("tone");
    expect(sourceFor(settings, {}, "poke")).toBe("builtIn");
    expect(sourceFor({ ...settings, sources: { poke: "builtIn" } }, { poke: "{}" }, "poke")).toBe("builtIn");
  });
});
