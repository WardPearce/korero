import type { DrawingKind, DrawingShape, DrawingStyle, StrokePoints } from "korero-chat/source";

export interface Point { x: number; y: number }
export interface Rect extends Point { w: number; h: number }
export interface Viewport extends Point { scale: number }
export const batchPoints = 32;
export const presenceInterval = 140;
export const presenceLifetime = 2500;

export function isStroke(kind: DrawingKind) {
  return kind === "pen" || kind === "pencil" || kind === "highlighter";
}

export function normalized({ x, y, w, h }: Rect): Rect {
  return { x: x + Math.min(0, w), y: y + Math.min(0, h), w: Math.abs(w), h: Math.abs(h) };
}

export function bounds(shape: DrawingShape): Rect {
  if (!shape.points?.length) return normalized(shape);
  let left = 0, right = 0, top = 0, bottom = 0;
  for (let i = 0; i < shape.points.length; i += 3) {
    const x = shape.points[i]!, y = shape.points[i + 1]!;
    left = Math.min(left, x);
    right = Math.max(right, x);
    top = Math.min(top, y);
    bottom = Math.max(bottom, y);
  }
  return { x: shape.x + left, y: shape.y + top, w: right - left, h: bottom - top };
}

export function contentBounds(shapes: Iterable<DrawingShape>): Rect {
  let left = Infinity, right = -Infinity, top = Infinity, bottom = -Infinity;
  for (const shape of shapes) {
    const box = bounds(shape);
    const padding = shape.style.width + (shape.kind === "arrow" ? 20 : 0);
    left = Math.min(left, box.x - padding);
    right = Math.max(right, box.x + box.w + padding);
    top = Math.min(top, box.y - padding);
    bottom = Math.max(bottom, box.y + box.h + padding);
  }
  return left === Infinity ? { x: 0, y: 0, w: 640, h: 360 }
    : { x: left - 12, y: top - 12, w: right - left + 24, h: bottom - top + 24 };
}

export function world(view: Viewport, position: Point): Point {
  return { x: (position.x - view.x) / view.scale, y: (position.y - view.y) / view.scale };
}

export function zoomAt(view: Viewport, at: Point, ratio: number, to = at): Viewport {
  const scale = Math.min(8, Math.max(0.0001, view.scale * ratio));
  const anchor = world(view, at);
  return { scale, x: to.x - anchor.x * scale, y: to.y - anchor.y * scale };
}

export function fit(box: Rect, width: number, height: number): Viewport {
  const scale = Math.min(4, (Math.max(40, width - 32)) / Math.max(1, box.w),
    (Math.max(40, height - 32)) / Math.max(1, box.h));
  return { scale, x: (width - box.w * scale) / 2 - box.x * scale, y: (height - box.h * scale) / 2 - box.y * scale };
}

function segmentDistance(point: Point, ax: number, ay: number, bx: number, by: number) {
  const dx = bx - ax, dy = by - ay;
  const ratio = Math.max(0, Math.min(1, ((point.x - ax) * dx + (point.y - ay) * dy) / (dx * dx + dy * dy || 1)));
  return Math.hypot(point.x - ax - ratio * dx, point.y - ay - ratio * dy);
}

export function hit(shape: DrawingShape, point: Point, slop: number) {
  const b = bounds(shape), tolerance = slop + shape.style.width / 2;
  if (point.x < b.x - tolerance || point.x > b.x + b.w + tolerance ||
      point.y < b.y - tolerance || point.y > b.y + b.h + tolerance) return false;
  if (shape.points?.length) {
    const points = shape.points, local = { x: point.x - shape.x, y: point.y - shape.y };
    for (let i = 0; i < points.length; i += 3) {
      if (segmentDistance(local, points[i]!, points[i + 1]!, points[i + 3] ?? points[i]!,
        points[i + 4] ?? points[i + 1]!) <= tolerance) return true;
    }
    return false;
  }
  if (shape.kind === "line" || shape.kind === "arrow") {
    return segmentDistance(point, shape.x, shape.y, shape.x + shape.w, shape.y + shape.h) <= tolerance;
  }
  return true;
}

export function resizeShape<T extends DrawingShape>(shape: T, { x, y, w, h }: Rect): T {
  const points = shape.points?.map((value, index) => {
    if (index % 3 === 2) return value;
    const oldSize = index % 3 === 0 ? shape.w : shape.h;
    const size = index % 3 === 0 ? w : h;
    return Math.round(oldSize === 0 ? value : value * size / oldSize);
  });
  return { ...shape, x, y, w, h, points };
}

export function appendPoint(points: StrokePoints, start: Point, next: Point, pressure: number, scale: number, maximum: number) {
  const x = Math.round(next.x - start.x), y = Math.round(next.y - start.y);
  const count = points.length / 3;
  if (count >= maximum || (count > 0 && Math.hypot(x - points.at(-3)!, y - points.at(-2)!) < Math.max(1, 1.5 / scale))) return;
  points.push(x, y, Math.round(pressure * 100));
}

export function previewPoints(points: StrokePoints) {
  const count = points.length / 3;
  if (count <= batchPoints) return points.slice();
  const preview: StrokePoints = [];
  for (let i = 0; i < batchPoints; i++) {
    const start = Math.round(i * (count - 1) / (batchPoints - 1)) * 3;
    preview.push(...points.slice(start, start + 3));
  }
  return preview;
}

export function strokeSize(style: DrawingStyle, pressure: number) {
  return style.width * (0.25 + 0.75 * pressure / 100);
}

export function cursorColor(id: string) {
  let hash = 0;
  for (const value of id) hash = Math.imul(hash, 31) + value.charCodeAt(0);
  return `hsl(${Math.abs(hash) % 360} 80% 42%)`;
}

export function arrowEnds(w: number, h: number, width: number) {
  const length = Math.min(Math.hypot(w, h), 10 + 3 * width);
  const direction = Math.atan2(h, w);
  return [-Math.PI / 6, Math.PI / 6].map((offset) => ({
    x: w - length * Math.cos(direction + offset), y: h - length * Math.sin(direction + offset),
  }));
}

function wrappedText(shape: DrawingShape) {
  const size = shape.style.textSize, box = normalized(shape);
  const capacity = Math.max(1, Math.floor((box.w - 12) / (size * 0.65)));
  return (shape.text ?? "").split(/\r?\n/).flatMap((line) => {
    const chars = [...line];
    if (!chars.length) return [""];
    const result: string[] = [];
    for (let i = 0; i < chars.length; i += capacity) result.push(chars.slice(i, i + capacity).join(""));
    return result;
  });
}

export function textLines(shape: DrawingShape) {
  return wrappedText(shape).slice(0, Math.max(1, Math.floor((Math.abs(shape.h) - 8) / (shape.style.textSize * 1.25))));
}

export function fitTextHeight(shape: DrawingShape) {
  const height = Math.ceil(8 + wrappedText(shape).length * shape.style.textSize * 1.25);
  return (shape.h < 0 ? -1 : 1) * Math.max(Math.abs(shape.h), height);
}
