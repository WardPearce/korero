/**
 * Advanced users can replace any UI cue with their own Tone.js phrase, written as JSON.
 * A custom cue is data, never code: it plays notes on the built-in instruments or on extra
 * Tone.js synths it declares, and every number is bounded so a shared cue cannot run long,
 * stack hundreds of voices or escape the app's limiter.
 */

export const sounds = [
  "message", "directMessage", "mention", "poke", "connect", "disconnect", "channel", "memberJoined", "memberLeft",
  "mute", "unmute", "deafen", "undeafen", "afk", "back", "screenShareStart", "screenShareStop", "cameraStart", "cameraStop",
  "screenShareViewerJoined", "screenShareViewerLeft", "activityStart", "activityEnd", "talkRequest",
] as const;
export type Sound = typeof sounds[number];

export const builtInInstruments = ["bell", "pluck", "pad", "knock"] as const;
export type BuiltInInstrument = typeof builtInInstruments[number];

/** Tone.js monophonic synths that `Tone.PolySynth` can drive. */
export const synthTypes = ["Synth", "AMSynth", "FMSynth", "DuoSynth", "MonoSynth", "MembraneSynth", "MetalSynth"] as const;
export type SynthType = typeof synthTypes[number];

export type Note = [instrument: string, pitch: string | number, at: number, length: number, velocity: number];
export interface InstrumentDefinition { synth: SynthType; options?: Record<string, unknown> }
export interface Cue {
  notes: Note[];
  swish?: "up" | "down";
  /** Extra synths, keyed by the name notes use. Built-in names cannot be redefined. */
  instruments?: Record<string, InstrumentDefinition>;
}

export const limits = { notes: 48, instruments: 4, start: 4, length: 4, end: 5, source: 8000, optionDepth: 4 } as const;

/** `key` names a message at `settings.notifications.customSounds.errors.<key>`. */
export interface CueError { key: string; values?: Record<string, string | number> }
export type ParseResult = { ok: true; cue: Cue } | { ok: false; error: CueError };

const pitchPattern = /^[A-Ga-g](?:#{1,2}|b{1,2})?-?\d$/;
const namePattern = /^[a-zA-Z][\w-]{0,23}$/;

function fail(key: string, values?: CueError["values"]): ParseResult {
  return { ok: false, error: { key, values } };
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === "object" && !Array.isArray(value);

const inRange = (value: unknown, min: number, max: number): value is number =>
  typeof value === "number" && Number.isFinite(value) && value >= min && value <= max;

/** Synth options must be plain JSON: finite numbers, strings, booleans and shallow objects. */
function plainOptions(value: unknown, depth = 0): boolean {
  if (typeof value === "string" || typeof value === "boolean") return true;
  if (typeof value === "number") return Number.isFinite(value);
  if (depth >= limits.optionDepth) return false;
  if (Array.isArray(value)) return value.length <= 64 && value.every((item) => plainOptions(item, depth + 1));
  return isRecord(value) && Object.entries(value).every(([key, item]) => key !== "__proto__" && plainOptions(item, depth + 1));
}

export function parseCue(source: string): ParseResult {
  if (source.length > limits.source) return fail("tooLong", { max: limits.source });
  let value: unknown;
  try {
    value = JSON.parse(source);
  } catch {
    return fail("json");
  }
  if (!isRecord(value)) return fail("shape");

  const instruments: Record<string, InstrumentDefinition> = {};
  if (value.instruments !== undefined) {
    if (!isRecord(value.instruments)) return fail("instruments");
    const entries = Object.entries(value.instruments);
    if (entries.length > limits.instruments) return fail("tooManyInstruments", { max: limits.instruments });
    for (const [name, definition] of entries) {
      if (!namePattern.test(name)) return fail("instrumentName", { name });
      if ((builtInInstruments as readonly string[]).includes(name)) return fail("instrumentReserved", { name });
      if (!isRecord(definition) || !(synthTypes as readonly string[]).includes(definition.synth as string)) {
        return fail("synth", { name, synths: synthTypes.join(", ") });
      }
      if (definition.options !== undefined && (!isRecord(definition.options) || !plainOptions(definition.options))) {
        return fail("options", { name });
      }
      instruments[name] = {
        synth: definition.synth as SynthType,
        ...(definition.options ? { options: definition.options as Record<string, unknown> } : {}),
      };
    }
  }

  if (!Array.isArray(value.notes) || !value.notes.length) return fail("notes");
  if (value.notes.length > limits.notes) return fail("tooManyNotes", { max: limits.notes });
  const notes: Note[] = [];
  for (const [index, note] of value.notes.entries()) {
    const position = index + 1;
    if (!Array.isArray(note) || note.length !== 5) return fail("note", { position });
    const [instrument, pitch, at, length, velocity] = note as unknown[];
    if (typeof instrument !== "string" || !((builtInInstruments as readonly string[]).includes(instrument) || instrument in instruments)) {
      return fail("unknownInstrument", { position, name: String(instrument) });
    }
    if (!(typeof pitch === "string" ? pitchPattern.test(pitch) : inRange(pitch, 20, 20000))) return fail("pitch", { position });
    if (!inRange(at, 0, limits.start)) return fail("start", { position, max: limits.start });
    if (!inRange(length, 0.01, limits.length)) return fail("length", { position, max: limits.length });
    if (at + length > limits.end) return fail("end", { position, max: limits.end });
    if (!inRange(velocity, 0, 1)) return fail("velocity", { position });
    notes.push([instrument, pitch as string | number, at, length, velocity]);
  }

  if (value.swish !== undefined && value.swish !== "up" && value.swish !== "down") return fail("swish");
  return {
    ok: true,
    cue: {
      notes,
      ...(value.swish ? { swish: value.swish as "up" | "down" } : {}),
      ...(Object.keys(instruments).length ? { instruments } : {}),
    },
  };
}

/** Formats a cue the way the editor shows it: one note per line. */
export function formatCue(cue: Cue) {
  const lines = ["{"];
  if (cue.instruments) {
    lines.push(`  "instruments": ${JSON.stringify(cue.instruments, null, 2).replaceAll("\n", "\n  ")},`);
  }
  if (cue.swish) lines.push(`  "swish": ${JSON.stringify(cue.swish)},`);
  lines.push(`  "notes": [`, cue.notes.map((note) => `    ${JSON.stringify(note)}`).join(",\n"), "  ]", "}");
  return lines.join("\n");
}

const storageKey = "korero:custom-sounds";

/** Saved source text per sound; entries that no longer parse are dropped. */
export function readCustomSounds(storage: Pick<Storage, "getItem"> = localStorage): Partial<Record<Sound, string>> {
  try {
    const saved = JSON.parse(storage.getItem(storageKey) ?? "null") as unknown;
    if (!isRecord(saved)) return {};
    return Object.fromEntries(Object.entries(saved).filter(([sound, source]) =>
      (sounds as readonly string[]).includes(sound) && typeof source === "string" && parseCue(source).ok));
  } catch {
    return {};
  }
}

export function saveCustomSounds(value: Partial<Record<Sound, string>>, storage: Pick<Storage, "setItem" | "removeItem"> = localStorage) {
  try {
    if (Object.keys(value).length) storage.setItem(storageKey, JSON.stringify(value));
    else storage.removeItem(storageKey);
    return true;
  } catch {
    return false;
  }
}
