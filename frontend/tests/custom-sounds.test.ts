import { describe, expect, test } from "bun:test";
import { formatCue, limits, parseCue, readCustomSounds, saveCustomSounds } from "../src/lib/custom-sounds";

const errorKey = (source: string) => {
  const result = parseCue(source);
  return result.ok ? undefined : result.error.key;
};

describe("custom cues", () => {
  test("accept notes on built-in and declared instruments", () => {
    const result = parseCue(JSON.stringify({
      instruments: { lead: { synth: "AMSynth", options: { harmonicity: 2, envelope: { release: 0.3 } } } },
      swish: "up",
      notes: [["bell", "C5", 0, 0.2, 0.5], ["lead", 440, 0.1, 0.3, 1], ["pad", "F#3", 0.2, 0.5, 0]],
    }));
    expect(result.ok).toBe(true);
    if (result.ok) expect(parseCue(formatCue(result.cue))).toEqual(result);
  });

  test("reject malformed input with a specific reason", () => {
    expect(errorKey("{")).toBe("json");
    expect(errorKey("[]")).toBe("shape");
    expect(errorKey('{"notes":[]}')).toBe("notes");
    expect(errorKey('{"notes":[["bell","C5",0,0.2]]}')).toBe("note");
    expect(errorKey('{"notes":[["lead","C5",0,0.2,0.5]]}')).toBe("unknownInstrument");
    expect(errorKey('{"notes":[["bell","H5",0,0.2,0.5]]}')).toBe("pitch");
    expect(errorKey('{"notes":[["bell",5,0,0.2,0.5]]}')).toBe("pitch");
    expect(errorKey('{"notes":[["bell","C5",-1,0.2,0.5]]}')).toBe("start");
    expect(errorKey('{"notes":[["bell","C5",0,0,0.5]]}')).toBe("length");
    expect(errorKey('{"notes":[["bell","C5",3,3,0.5]]}')).toBe("end");
    expect(errorKey('{"notes":[["bell","C5",0,0.2,2]]}')).toBe("velocity");
    expect(errorKey('{"swish":"sideways","notes":[["bell","C5",0,0.2,0.5]]}')).toBe("swish");
  });

  test("keep instrument definitions to Tone's synths and plain options", () => {
    const note = [["x", "C5", 0, 0.2, 0.5]];
    expect(errorKey(JSON.stringify({ instruments: { x: { synth: "Player" } }, notes: note }))).toBe("synth");
    expect(errorKey(JSON.stringify({ instruments: { bell: { synth: "Synth" } }, notes: note }))).toBe("instrumentReserved");
    expect(errorKey(JSON.stringify({ instruments: { "bad name": { synth: "Synth" } }, notes: note }))).toBe("instrumentName");
    expect(errorKey(JSON.stringify({ instruments: { x: { synth: "Synth", options: { a: { b: { c: { d: { e: 1 } } } } } } }, notes: note })))
      .toBe("options");
    const many = Object.fromEntries(Array.from({ length: limits.instruments + 1 }, (_, i) => [`s${i}`, { synth: "Synth" }]));
    expect(errorKey(JSON.stringify({ instruments: many, notes: note }))).toBe("tooManyInstruments");
  });

  test("bound the size of a cue", () => {
    const notes = Array.from({ length: limits.notes + 1 }, () => ["bell", "C5", 0, 0.1, 0.5]);
    expect(errorKey(JSON.stringify({ notes }))).toBe("tooManyNotes");
    expect(errorKey(" ".repeat(limits.source + 1))).toBe("tooLong");
  });

  test("storage drops unknown sounds and cues that no longer parse", () => {
    const store = new Map<string, string>();
    const storage = { getItem: (key: string) => store.get(key) ?? null, setItem: (key: string, value: string) => { store.set(key, value); },
      removeItem: (key: string) => { store.delete(key); } };
    const valid = '{"notes":[["bell","C5",0,0.2,0.5]]}';
    store.set("korero:custom-sounds", JSON.stringify({ poke: valid, mention: "{", nope: valid }));
    expect(readCustomSounds(storage)).toEqual({ poke: valid });
    expect(saveCustomSounds({}, storage)).toBe(true);
    expect(store.size).toBe(0);
  });
});
