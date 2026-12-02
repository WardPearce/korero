import type * as Phaser from "phaser";
import type { ActivityUpdate, SceneContext } from "./bridge";
import type { BoardTheme } from "./theme";

/**
 * Small pieces shared by board game scenes. Scenes compose these rather than inheriting from a base scene:
 * layout and coordinate maths, highlights, piece movement, input handling and the bridge wiring.
 */

/** The data every activity scene is started with. */
export interface SceneData<View, Action> {
  context: SceneContext<View, Action>;
  /** Device pixels per CSS pixel. The canvas renders at device resolution, so sizes in CSS pixels are multiplied by this. */
  pixelRatio: number;
}

export interface Rect { x: number; y: number; width: number; height: number }

/** The largest square of `cells`×`rows` that fits `area` after `padding`, centred. */
export function fitGrid(area: Rect, columns: number, rows: number, padding = 0) {
  const cell = Math.max(1, Math.floor(Math.min((area.width - padding * 2) / columns, (area.height - padding * 2) / rows)));
  const width = cell * columns;
  const height = cell * rows;
  return { x: area.x + Math.floor((area.width - width) / 2), y: area.y + Math.floor((area.height - height) / 2), width, height, cell };
}

/**
 * A rectangular board of cells with an optional half-turn, so each player sees their own side at the bottom.
 * Board coordinates are fixed; screen coordinates depend on the viewer.
 */
export class GridBoard {
  constructor(public layout: ReturnType<typeof fitGrid>, readonly columns: number, readonly rows: number, public flipped = false) {}

  /** The screen centre of a board cell. */
  center(column: number, row: number) {
    const [screenColumn, screenRow] = this.flipped ? [this.columns - 1 - column, this.rows - 1 - row] : [column, row];
    const { x, y, cell } = this.layout;
    return { x: x + screenColumn * cell + cell / 2, y: y + screenRow * cell + cell / 2 };
  }

  /** The board cell under a screen point, or null outside the board. */
  cellAt(pointX: number, pointY: number) {
    const { x, y, cell, width, height } = this.layout;
    if (pointX < x || pointY < y || pointX >= x + width || pointY >= y + height) return null;
    const screenColumn = Math.floor((pointX - x) / cell);
    const screenRow = Math.floor((pointY - y) / cell);
    return this.flipped ? { column: this.columns - 1 - screenColumn, row: this.rows - 1 - screenRow } : { column: screenColumn, row: screenRow };
  }

  /** The cell's top-left corner on screen. */
  origin(column: number, row: number) {
    const { x, y } = this.center(column, row);
    const half = this.layout.cell / 2;
    return { x: x - half, y: y - half };
  }
}

export type HighlightStyle = "selected" | "target" | "capture" | "last" | "check" | "hover";

/** Draws highlight marks for cells onto one graphics layer, replacing what was there. */
export function drawHighlights(graphics: Phaser.GameObjects.Graphics, cells: { x: number; y: number; style: HighlightStyle }[], size: number,
  theme: BoardTheme, ratio: number) {
  graphics.clear();
  for (const { x, y, style } of cells) {
    const left = x - size / 2;
    const top = y - size / 2;
    switch (style) {
      case "selected":
        graphics.fillStyle(theme.primary, 0.38).fillRect(left, top, size, size);
        break;
      case "last":
        graphics.fillStyle(theme.accent, 0.3).fillRect(left, top, size, size);
        break;
      case "check":
        graphics.fillStyle(theme.danger, 0.55).fillCircle(x, y, size * 0.48);
        break;
      case "hover":
        graphics.lineStyle(3 * ratio, theme.primary, 0.9).strokeRect(left + 1.5 * ratio, top + 1.5 * ratio, size - 3 * ratio, size - 3 * ratio);
        break;
      case "target":
        graphics.fillStyle(theme.dark ? 0x000000 : 0x1b2a33, 0.28).fillCircle(x, y, size * 0.16);
        break;
      case "capture":
        graphics.lineStyle(Math.max(3, size * 0.08), theme.dark ? 0x000000 : 0x1b2a33, 0.32).strokeCircle(x, y, size * 0.44);
        break;
    }
  }
}

/** Counts reasons to ignore input, such as an animation or a move waiting for the server. */
export class InputLock {
  private holders = 0;
  get locked() { return this.holders > 0; }
  /** Locks until the returned function is called; calling it twice has no effect. */
  hold() {
    this.holders++;
    let released = false;
    return () => {
      if (released) return;
      released = true;
      this.holders--;
    };
  }
}

/** Glides an object to a point, cancelling any glide already running on it. Reduced motion jumps instead. */
export function glide(scene: Phaser.Scene, target: Phaser.GameObjects.Components.Transform & Phaser.GameObjects.GameObject, x: number, y: number,
  options: { duration?: number; reducedMotion?: boolean; onComplete?: () => void } = {}) {
  scene.tweens.killTweensOf(target);
  if (options.reducedMotion || !options.duration) {
    target.setPosition(x, y);
    options.onComplete?.();
    return;
  }
  scene.tweens.add({ targets: target, x, y, duration: options.duration, ease: "Cubic.easeOut", onComplete: () => options.onComplete?.() });
}

/** A short horizontal shake for a rejected move. */
export function shake(scene: Phaser.Scene, target: Phaser.GameObjects.Components.Transform & Phaser.GameObjects.GameObject, distance: number,
  reducedMotion: boolean) {
  if (reducedMotion) return;
  const start = target.x;
  scene.tweens.add({ targets: target, x: start + distance, duration: 45, yoyo: true, repeat: 2, ease: "Sine.easeInOut",
    onComplete: () => target.setX(start) });
}

/** Whether any tween is still running, so the host can let an idle board stop rendering. */
export const animating = (scene: Phaser.Scene) => scene.tweens.getTweens().some((tween) => tween.isPlaying());

/**
 * Wires a scene to its bridge: state updates, theme changes and resizes call the scene's handlers, and everything
 * is unsubscribed when the scene shuts down, so reopening an activity never doubles listeners.
 */
export function bindScene<View, Action>(scene: Phaser.Scene, context: SceneContext<View, Action>, handlers: {
  update(update: ActivityUpdate<View>): void;
  theme(theme: BoardTheme): void;
  resize(width: number, height: number): void;
}) {
  const stopUpdates = context.subscribe((update) => handlers.update(update));
  const stopTheme = context.onTheme((theme) => handlers.theme(theme));
  const resize = (size: Phaser.Structs.Size) => handlers.resize(size.width, size.height);
  scene.scale.on("resize", resize);
  const stop = () => {
    stopUpdates();
    stopTheme();
    scene.scale.off("resize", resize);
  };
  scene.events.once("shutdown", stop);
  scene.events.once("destroy", stop);
}

/**
 * Pointer handling for boards: tap a piece then a target, or drag a piece onto a target.
 * The game supplies the rules for what can be picked and where it may go; this only tracks the gesture.
 */
export class PieceInput<Key> {
  selected: Key | null = null;
  private dragging: { pointerId: number; key: Key; object: Phaser.GameObjects.Components.Transform; startX: number; startY: number; moved: boolean } | null = null;

  constructor(private readonly scene: Phaser.Scene, private readonly options: {
    lock: InputLock;
    /** The piece under a screen point that the viewer may move, if any. */
    pieceAt(x: number, y: number): { key: Key; object: Phaser.GameObjects.Components.Transform } | null;
    /** The drop target under a screen point, if any. */
    targetAt(x: number, y: number): unknown;
    /** Called when the selection changes, to redraw highlights. */
    selectionChanged(key: Key | null): void;
    /** A piece was released on a target. Return false to snap it back. */
    drop(key: Key, target: unknown): void;
    /** The dragged piece returns to its square. */
    restore(key: Key): void;
    /** Tap or drag distance, in device pixels, before a press counts as a drag. */
    dragThreshold: number | (() => number);
  }) {
    scene.input.on("pointerdown", this.down, this);
    scene.input.on("pointermove", this.move, this);
    scene.input.on("pointerup", this.up, this);
    scene.input.on("pointerupoutside", this.cancel, this);
    scene.input.on("pointercancel", this.cancel, this);
    scene.events.once("shutdown", () => this.dispose());
  }

  clear() {
    if (this.dragging) this.options.restore(this.dragging.key);
    this.dragging = null;
    if (this.selected !== null) {
      this.selected = null;
      this.options.selectionChanged(null);
    }
  }

  private threshold() { return typeof this.options.dragThreshold === "function" ? this.options.dragThreshold() : this.options.dragThreshold; }

  private down(pointer: Phaser.Input.Pointer) {
    if (this.options.lock.locked || this.dragging || !pointer.primaryDown) return;
    const piece = this.options.pieceAt(pointer.x, pointer.y);
    if (this.selected !== null && (!piece || piece.key !== this.selected)) {
      const target = this.options.targetAt(pointer.x, pointer.y);
      if (target !== null && target !== undefined) {
        const key = this.selected;
        this.selected = null;
        this.options.selectionChanged(null);
        this.options.drop(key, target);
        return;
      }
    }
    if (!piece) {
      this.clear();
      return;
    }
    this.dragging = { pointerId: pointer.id, key: piece.key, object: piece.object, startX: pointer.x, startY: pointer.y, moved: false };
    if (this.selected !== piece.key) {
      this.selected = piece.key;
      this.options.selectionChanged(piece.key);
    }
  }

  private move(pointer: Phaser.Input.Pointer) {
    const drag = this.dragging;
    if (!drag || drag.pointerId !== pointer.id || !pointer.isDown) return;
    if (!drag.moved && Math.hypot(pointer.x - drag.startX, pointer.y - drag.startY) < this.threshold()) return;
    drag.moved = true;
    this.scene.tweens.killTweensOf(drag.object);
    drag.object.setPosition(pointer.x, pointer.y);
  }

  private up(pointer: Phaser.Input.Pointer) {
    const drag = this.dragging;
    if (!drag || drag.pointerId !== pointer.id) return;
    this.dragging = null;
    if (pointer.wasCanceled) {
      this.options.restore(drag.key);
      this.selected = null;
      this.options.selectionChanged(null);
      return;
    }
    if (!drag.moved) return;
    const target = this.options.targetAt(pointer.x, pointer.y);
    if (target === null || target === undefined) {
      this.options.restore(drag.key);
      return;
    }
    this.selected = null;
    this.options.selectionChanged(null);
    this.options.drop(drag.key, target);
  }

  private cancel(pointer: Phaser.Input.Pointer) {
    if (this.dragging?.pointerId !== pointer.id) return;
    const key = this.dragging.key;
    this.dragging = null;
    this.options.restore(key);
    this.selected = null;
    this.options.selectionChanged(null);
  }

  dispose() {
    this.scene.input?.off("pointerdown", this.down, this);
    this.scene.input?.off("pointermove", this.move, this);
    this.scene.input?.off("pointerup", this.up, this);
    this.scene.input?.off("pointerupoutside", this.cancel, this);
    this.scene.input?.off("pointercancel", this.cancel, this);
  }
}

/** The shared sound for a finished game from this viewer's side: victory, defeat, a draw, or a neutral end for spectators. */
export function outcomeSound(detail: { result: { winners: number[]; draw: boolean } | null; you: { seat: number | null } }) {
  const result = detail.result;
  if (!result) return null;
  if (result.draw) return "draw";
  if (detail.you.seat === null) return "gameEnd";
  return result.winners.includes(detail.you.seat) ? "victory" : "defeat";
}

/** Whether a live update just handed the turn to this viewer. */
export function turnArrived(previousTurn: number | null, nextTurn: number | null, seat: number | null) {
  return seat !== null && nextTurn === seat && previousTurn !== seat;
}
