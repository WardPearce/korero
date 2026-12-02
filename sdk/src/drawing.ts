export const drawingKinds = ["pen", "pencil", "highlighter", "line", "arrow", "rectangle", "ellipse", "text", "sticky"] as const;
export type DrawingKind = typeof drawingKinds[number];
/** Flat triples of local x, y and normalized pressure. */
export type StrokePoints = number[];
export interface DrawingStyle {
  color: string;
  width: number;
  opacity: number;
  fill: string | null;
  outline: boolean;
  textSize: number;
}

export interface DrawingShape {
  id: string;
  kind: DrawingKind;
  x: number;
  y: number;
  w: number;
  h: number;
  style: DrawingStyle;
  points?: StrokePoints;
  text?: string;
}

export interface DrawingObject extends DrawingShape {
  authorId: string;
  layer: number;
  revision: number;
}

export type BoardMode = "everyone" | "organiser" | "readonly";
export interface BoardView {
  mode: BoardMode;
  background: string;
  grid: boolean;
  documentRevision: number;
  maxPoints: number;
  maxActionBytes: number;
}

export interface BoardDelta {
  type: "drawing.delta";
  from: number;
  to: number;
  clear?: boolean;
  remove?: string;
  put?: DrawingObject;
  append?: { id: string; points: StrokePoints; w: number; h: number };
}

export interface BoardPage {
  revision: number;
  objects: DrawingObject[];
  next: number | null;
}

export interface DrawingPresence {
  x: number;
  y: number;
  selection?: string;
  preview?: DrawingShape;
}

export function applyBoardDelta(objects: ReadonlyMap<string, DrawingObject>, revision: number, delta: BoardDelta) {
  if (delta.from !== revision || delta.to !== revision + 1) return null;
  const next = delta.clear ? new Map<string, DrawingObject>() : new Map(objects);
  if (delta.remove) next.delete(delta.remove);
  if (delta.put) next.set(delta.put.id, delta.put);
  if (delta.append) {
    const { id, points, w, h } = delta.append;
    const object = next.get(id);
    if (!object?.points) return null;
    next.set(id, { ...object, w, h, revision: delta.to, points: [...object.points, ...points] });
  }
  return next;
}
