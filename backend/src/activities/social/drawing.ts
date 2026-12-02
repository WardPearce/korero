import { drawingKinds, type BoardDelta, type BoardMode, type BoardPage, type BoardView, type DrawingObject,
  type DrawingPresence, type DrawingShape, type DrawingStyle } from "../../../../sdk/src/drawing";
import { fail } from "../../security/errors";
import type { GameContext } from "../types";
import { choice, integer, number, record } from "./input";

const coord = (input: unknown) => number(input, -1_000_000, 1_000_000);
const modes = ["everyone", "organiser", "readonly"] as const;
const snapshotPageBytes = 96 * 1024;
const historyBytes = 2 * 1024 * 1024;
const maxBatch = 512;

export interface DrawingLimits {
  board_objects: number;
  board_points: number;
  board_bytes: number;
  board_history: number;
  board_action_bytes: number;
}

type BoardSettings = { mode: BoardMode; background: string; grid: boolean };
type BoardAction = { type: "settings"; settings: BoardSettings } | { type: "create"; shape: DrawingShape } |
  { type: "update"; id: string; revision: number; x: number; y: number; w: number; h: number } |
  { type: "editText"; id: string; revision: number; text: string; h?: number } |
  { type: "append"; id: string; revision: number; points: number[]; w: number; h: number } |
  { type: "delete" | "front" | "back"; id: string; revision: number } |
  { type: "undo" | "redo" } | { type: "clear"; revision: number };

interface Entry {
  object: DrawingObject;
  /** The content identity survives undo/redo while public object revisions remain monotonic. */
  identity: object;
  bytes: number;
}

interface Edit {
  actor: string;
  id: string;
  before?: Entry;
  after?: Entry;
  undone?: boolean;
  order: number;
}

interface Document {
  revision: number;
  objects: ReadonlyMap<string, Entry>;
  bytes: number;
  history: ReadonlyArray<Edit>;
  low: number;
  high: number;
  snapshots: Map<number, Document["objects"]>;
}

export type DrawingBoard = BoardSettings & { document: Document };

function color(input: unknown) {
  if (typeof input !== "string" || !/^#[0-9a-f]{6}$/i.test(input)) fail("INVALID_REQUEST");
  return input;
}

function objectId(input: unknown) {
  if (typeof input !== "string" || !/^[A-Za-z0-9_-]{12,64}$/.test(input)) fail("INVALID_REQUEST");
  return input;
}

function strokePoints(input: unknown, max: number) {
  if (!Array.isArray(input) || !input.length || input.length % 3 || input.length > max * 3) fail("INVALID_REQUEST");
  return input.map((value: unknown, i) => Math.round(i % 3 === 2 ? number(value, 0, 100) : coord(value)));
}

function drawingText(value: unknown) {
  if (typeof value !== "string" || !value.trim() || Buffer.byteLength(value) > 480) fail("INVALID_REQUEST");
  return value;
}

function shape(input: unknown, maxPoints: number): DrawingShape {
  const value = record(input);
  const { kind, id } = value;
  const raw = record(value.style);
  if (typeof raw.outline !== "boolean") fail("INVALID_REQUEST");
  const style: DrawingStyle = { color: color(raw.color), width: number(raw.width, 0.5, 100),
    opacity: number(raw.opacity, 0.05, 1), fill: raw.fill === null ? null : color(raw.fill),
    outline: raw.outline, textSize: number(raw.textSize, 8, 96) };
  const base = { id: objectId(id), kind: choice(kind, drawingKinds), x: coord(value.x), y: coord(value.y),
    w: coord(value.w), h: coord(value.h), style };
  if (kind === "pen" || kind === "pencil" || kind === "highlighter") return { ...base, points: strokePoints(value.points, maxPoints) };
  if (kind === "text" || kind === "sticky") {
    return { ...base, text: drawingText(value.text) };
  }
  return base;
}

export function drawingSettings(input: unknown): BoardSettings {
  const value = record(input ?? {});
  const grid = value.grid ?? true;
  if (typeof grid !== "boolean") fail("INVALID_REQUEST");
  return { mode: choice(value.mode ?? "everyone", modes), background: color(value.background ?? "#ffffff"), grid };
}

export function drawingAction(input: unknown): BoardAction {
  const value = record(input);
  switch (value.type) {
    case "settings": return { type: value.type, settings: drawingSettings(value.settings) };
    case "create": return { type: value.type, shape: shape(value.shape, maxBatch) };
    case "undo": case "redo": return { type: value.type };
    case "clear": return { type: value.type, revision: integer(value.revision, 0, Number.MAX_SAFE_INTEGER) };
  }
  const target = { id: objectId(value.id), revision: integer(value.revision, 1, Number.MAX_SAFE_INTEGER) };
  switch (value.type) {
    case "delete": case "front": case "back": return { type: value.type, ...target };
    case "update": return { type: value.type, ...target, x: coord(value.x), y: coord(value.y), w: coord(value.w), h: coord(value.h) };
    case "editText": return { type: value.type, ...target, text: drawingText(value.text),
      h: value.h === undefined ? undefined : coord(value.h) };
    case "append": return { type: value.type, ...target, points: strokePoints(value.points, maxBatch), w: coord(value.w), h: coord(value.h) };
    default: return fail("INVALID_REQUEST");
  }
}

export function drawingPresence(input: unknown): DrawingPresence {
  const value = record(input);
  return { x: coord(value.x), y: coord(value.y),
    selection: value.selection === undefined ? undefined : objectId(value.selection),
    preview: value.preview === undefined ? undefined : shape(value.preview, 32) };
}

export function createBoard(settings: BoardSettings): DrawingBoard {
  return { ...settings, document: { revision: 0, objects: new Map(), bytes: 0, history: [], low: 0, high: 0, snapshots: new Map() } };
}

export function boardView(board: DrawingBoard, limits: DrawingLimits): BoardView {
  const { document, ...settings } = board;
  return { ...settings, documentRevision: document.revision, maxPoints: limits.board_points, maxActionBytes: limits.board_action_bytes };
}

export function readBoard(board: DrawingBoard, revision: number | undefined, offset: number): BoardPage {
  const doc = board.document;
  const version = revision ?? doc.revision;
  if (doc.revision === version && !doc.snapshots.has(version)) {
    doc.snapshots.set(version, doc.objects);
    if (doc.snapshots.size > 3) doc.snapshots.delete(doc.snapshots.keys().next().value!);
  }
  const snapshot = doc.snapshots.get(version);
  if (!snapshot) fail("CONFLICT");
  if (offset > snapshot.size) fail("INVALID_REQUEST");
  let bytes = 0;
  let index = 0;
  const objects: DrawingObject[] = [];
  for (const entry of snapshot.values()) {
    if (index++ < offset) continue;
    bytes += entry.bytes;
    if (objects.length && bytes > snapshotPageBytes) return { revision: version, objects, next: offset + objects.length };
    objects.push(entry.object);
  }
  return { revision: version, objects, next: null };
}

function entry(object: DrawingObject, identity = {}): Entry {
  return { object, identity, bytes: Buffer.byteLength(JSON.stringify(object)) + 1 };
}

function commit(doc: Document, id: string, replacement: Entry | undefined, context: GameContext, limits: DrawingLimits,
  history: Edit[], append?: Extract<BoardAction, { type: "append" }>) {
  const revision = doc.revision + 1;
  const before = doc.objects.get(id);
  const bytes = doc.bytes - (before?.bytes ?? 0) + (replacement?.bytes ?? 0);
  if (bytes > limits.board_bytes || (!before && replacement && doc.objects.size >= limits.board_objects)) fail("LIMIT");
  const objects = new Map(doc.objects);
  if (replacement) objects.set(id, replacement);
  else objects.delete(id);
  history.sort((first, second) => first.order - second.order);
  let retained = 0;
  for (let i = history.length - 1; i >= 0; i--) {
    retained += (history[i]!.after?.bytes ?? 0) + (history[i]!.before?.bytes ?? 0);
    if (retained > historyBytes || history.length - i > limits.board_history) {
      history = history.slice(i + 1);
      break;
    }
  }
  const change: BoardDelta = { type: "drawing.delta", from: doc.revision, to: revision };
  if (append) change.append = { id, points: append.points, w: append.w, h: append.h };
  else if (replacement) change.put = replacement.object;
  else change.remove = id;
  context.emit({ ...change, incremental: true });
  const layer = replacement?.object.layer ?? 0;
  return { ...doc, revision, bytes, objects, history, low: Math.min(doc.low, layer), high: Math.max(doc.high, layer) };
}

export function editBoard(board: DrawingBoard, action: BoardAction, actor: string, administer: boolean, context: GameContext, limits: DrawingLimits): DrawingBoard {
  const document = board.document;
  const revision = document.revision + 1;
  if (action.type === "settings") {
    if (!administer) fail("FORBIDDEN");
    return { ...board, ...action.settings };
  }
  if (action.type === "clear") {
    if (!administer) fail("FORBIDDEN");
    if (action.revision !== document.revision) fail("CONFLICT");
    const change: BoardDelta = { type: "drawing.delta", from: document.revision, to: revision, clear: true };
    context.emit({ ...change, incremental: true });
    return { ...board, document: { ...createBoard(board).document, revision, snapshots: document.snapshots } };
  }
  if (board.mode === "readonly" || (board.mode === "organiser" && !administer)) fail("FORBIDDEN");
  if (action.type === "undo" || action.type === "redo") {
    const redo = action.type === "redo";
    const target = document.history.filter((edit) => edit.actor === actor && Boolean(edit.undone) === redo)
      .sort((first, second) => second.order - first.order)[0];
    if (!target) return board;
    const current = document.objects.get(target.id);
    const expected = redo ? target.before : target.after;
    if (current?.identity !== expected?.identity) fail("CONFLICT");
    const restore = redo ? target.after : target.before;
    const replacement = restore ? entry({ ...restore.object, revision }, restore.identity) : undefined;
    const history = document.history.map((edit) => edit === target ? { ...edit, undone: !redo, order: revision } : edit);
    return { ...board, document: commit(document, target.id, replacement, context, limits, history) };
  }
  const id = action.type === "create" ? action.shape.id : "id" in action ? action.id : fail("INVALID_REQUEST");
  const before = document.objects.get(id);
  let after: Entry | undefined;
  switch (action.type) {
    case "create":
      if (before) fail("CONFLICT");
      if ((action.shape.points?.length ?? 0) > limits.board_points * 3) fail("LIMIT");
      after = entry({ ...action.shape, authorId: actor, revision, layer: document.high + 1 });
      break;
    case "update": case "editText": case "delete": case "append": case "front": case "back": {
      if (!before || before.object.revision !== action.revision) fail("CONFLICT");
      const object = before.object;
      if (action.type === "update") {
        const { x, y, w, h } = action;
        const points = object.points?.map((value, index) => {
          if (index % 3 === 2) return value;
          const size = index % 3 === 0 ? object.w : object.h;
          const target = index % 3 === 0 ? w : h;
          return coord(Math.round(size ? value * target / size : value));
        });
        after = entry({ ...object, x, y, w, h, points, revision });
      } else if (action.type === "editText") {
        if (object.kind !== "text" && object.kind !== "sticky") fail("INVALID_REQUEST");
        if (object.text === action.text && (action.h === undefined || object.h === action.h)) return board;
        after = entry({ ...object, text: action.text, h: action.h ?? object.h, revision });
      } else if (action.type === "append") {
        if (object.authorId !== actor || !object.points) fail("FORBIDDEN");
        const points = [...object.points, ...action.points];
        if (points.length > limits.board_points * 3) fail("LIMIT");
        after = entry({ ...object, points, w: action.w, h: action.h, revision });
      } else if (action.type !== "delete") {
        after = entry({ ...object, layer: action.type === "front" ? document.high + 1 : document.low - 1, revision });
      }
      break;
    }
    default: return fail("INVALID_REQUEST");
  }
  const history = document.history.filter((edit) => !(edit.actor === actor && edit.undone));
  const creation = action.type === "append" ? history.findIndex((edit) => edit.actor === actor && !edit.before && edit.after?.identity === before?.identity) : -1;
  if (creation >= 0) history[creation] = { ...history[creation]!, after, order: revision };
  else history.push({ actor, id, before, after, order: revision });
  return { ...board, document: commit(document, id, after, context, limits, history, action.type === "append" ? action : undefined) };
}
