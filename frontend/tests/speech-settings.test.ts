import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { sounds } from "../src/lib/custom-sounds";
import en from "../src/lib/i18n/locales/en.json";
import { defaultSpeechSettings, maxSpokenLength, readSpeechSettings, saveSpeechSettings, speakableText, speechVoices } from "../src/lib/speech/speech-settings";

const storageWith = (value: unknown) => ({ getItem: () => (value === undefined ? null : JSON.stringify(value)) });

describe("speech settings", () => {
  test("default to off, with poke reading off", () => {
    expect(readSpeechSettings(storageWith(undefined))).toEqual({ enabled: false, voice: "af_heart", speed: 1, volume: 100, readPokes: false });
    expect(readSpeechSettings({ getItem: () => "{" })).toEqual(defaultSpeechSettings());
  });

  test("round-trip through storage", () => {
    const items = new Map<string, string>();
    const storage = { getItem: (key: string) => items.get(key) ?? null, setItem: (key: string, value: string) => { items.set(key, value); } };
    const settings = { enabled: true, voice: "bm_george" as const, speed: 1.25, volume: 60, readPokes: true };
    expect(saveSpeechSettings(settings, storage)).toBe(true);
    expect(readSpeechSettings(storage)).toEqual(settings);
  });

  test("drop unknown voices, clamp the speed and volume and only accept true to turn things on", () => {
    expect(readSpeechSettings(storageWith({ enabled: "yes", voice: "zz_nope", speed: 9, volume: 400, readPokes: 1 })))
      .toEqual({ enabled: false, voice: "af_heart", speed: 2, volume: 100, readPokes: false });
    expect(readSpeechSettings(storageWith({ volume: -5 })).volume).toBe(0);
    expect(readSpeechSettings(storageWith({ volume: "loud" })).volume).toBe(100);
    expect(readSpeechSettings(storageWith({ speed: 0.01 })).speed).toBe(0.5);
    expect(readSpeechSettings(storageWith({ speed: "fast" })).speed).toBe(1);
  });
});

describe("speech voices", () => {
  test("match the voices the native speech catalog offers", () => {
    const catalog = readFileSync(new URL("../src-tauri/src/speech/catalog.rs", import.meta.url), "utf8");
    const native = [...catalog.matchAll(/kokoro_voice\("(\w+)", \d+, Accent::(\w+)\)/g)]
      .map(([, id, accent]) => ({ id, accent: accent === "British" ? "uk" : "us" }));
    expect(native.sort((a, b) => a.id.localeCompare(b.id)))
      .toEqual(speechVoices.map(({ id, accent }) => ({ id, accent })).sort((a, b) => a.id.localeCompare(b.id)));
  });
});

describe("spoken event notifications", () => {
  test("every app sound has exactly one event phrase", () => {
    expect(Object.keys(en.speech.events).sort()).toEqual([...sounds].sort());
  });

  test("poke and voice-member phrases say what happened", () => {
    expect(en.speech.events.poke).toBe("You've been poked");
    expect(en.speech.events.memberJoined).toBe("User connected");
    expect(en.speech.events.memberLeft).toBe("User disconnected");
  });
});

describe("speakable text", () => {
  test("reads links as their site and drops markdown symbols", () => {
    expect(speakableText("look **here** https://www.example.com/a/b?c=1 now")).toBe("look here link to example.com now");
  });

  test("reads timestamp tokens with the given formatter", () => {
    expect(speakableText("meet <t:60:R> ok", (seconds) => `T${seconds}`)).toBe("meet T60 ok");
  });

  test("skips code blocks and collapses whitespace", () => {
    expect(speakableText("before\n```\nconst x = 1;\n```\n\n after")).toBe("before after");
  });

  test("cuts long text at a word", () => {
    const spoken = speakableText("word ".repeat(1000));
    expect(spoken.length).toBeLessThanOrEqual(maxSpokenLength + 1);
    expect(spoken.endsWith("word…")).toBe(true);
  });
});
