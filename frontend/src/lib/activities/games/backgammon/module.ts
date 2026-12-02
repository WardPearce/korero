import * as Phaser from "phaser";
import { soundBank } from "../../audio/shared-sounds";
import { bindScene, InputLock, outcomeSound, turnArrived, type SceneData } from "../../phaser/board";
import type { ActivityUpdate, SceneContext } from "../../phaser/bridge";
import { cssColor, mix } from "../../phaser/theme";
import { backgammonTurn, pointNumber, type BackgammonAction, type BackgammonView, type From, type Step, type To } from "./status";

export const sounds = soundBank({
  dice: (kit) => {
    for (let index = 0; index < 5; index++) kit.noise(0.04, index * 0.06, { frequency: 2200 + index * 300, q: 3, velocity: 0.3 - index * 0.03 });
  },
  diceLand: (kit) => { kit.wood("B4", 0.04, 0, 0.35); kit.wood("F4", 0.04, 0.05, 0.3); },
  move: (kit) => kit.wood("E4", 0.06, 0, 0.5),
  hit: (kit) => { kit.wood("A3", 0.08, 0, 0.75); kit.wood("E3", 0.1, 0.05, 0.5); },
  bearOff: (kit) => { kit.wood("C5", 0.05, 0, 0.45); kit.tone("G5", 0.05, 0.03, 0.15); },
  cube: (kit) => { kit.wood("C4", 0.06, 0, 0.5); kit.bell("G5", 0.2, 0.05, 0.2); },
  gameWon: (kit) => { kit.bell("E5", 0.15, 0, 0.25); kit.bell("A5", 0.3, 0.1, 0.25); },
  gameLost: (kit) => { kit.bell("A4", 0.18, 0, 0.22); kit.bell("E4", 0.3, 0.1, 0.22); },
});

type Context = SceneContext<BackgammonView, BackgammonAction>;
/** Where checkers rest: a point index, a side's bar or a side's tray of borne-off checkers. */
type Location = number | "bar0" | "bar1" | "off0" | "off1";
type Checker = Phaser.GameObjects.Arc & { side: 0 | 1 };

const locations: Location[] = [...Array.from({ length: 24 }, (_, index) => index), "bar0", "bar1", "off0", "off1"];
const barOf = (side: 0 | 1): Location => side === 0 ? "bar0" : "bar1";
const offOf = (side: 0 | 1): Location => side === 0 ? "off0" : "off1";
const fromLocation = (from: From, side: 0 | 1): Location => from === "bar" ? barOf(side) : from;
const toLocation = (to: To, side: 0 | 1): Location => to === "off" ? offOf(side) : to;

class BackgammonScene extends Phaser.Scene {
  private context!: Context;
  private ratio = 1;
  private board!: Phaser.GameObjects.Graphics;
  private marks!: Phaser.GameObjects.Graphics;
  private dice!: Phaser.GameObjects.Graphics;
  private labels: Phaser.GameObjects.Text[] = [];
  private checkers = new Map<Location, Checker[]>(locations.map((location) => [location, []]));
  private geometry = { x: 0, y: 0, column: 1, height: 1, checker: 1, trayWidth: 1 };
  private readonly lock = new InputLock();
  private selected: Location | null = null;
  private drag: { checker: Checker; from: Location; pointerId: number; startX: number; startY: number; moved: boolean } | null = null;
  /** Faces shown while the dice tumble; the real values replace them when the animation ends. */
  private tumbling: [number, number] | null = null;
  private tumbleTimer: Phaser.Time.TimerEvent | null = null;
  private previousTurn: number | null = null;
  private boardRevision = -1;
  private controlling: boolean | undefined;

  constructor() { super("board"); }

  init(data: SceneData<BackgammonView, BackgammonAction>) {
    this.context = data.context;
    this.ratio = data.pixelRatio;
  }

  private get view() { return this.context.detail().view; }
  /** The side drawn at the bottom: the viewer's own, or side 0 for spectators. */
  private get viewer(): 0 | 1 { return (this.context.seat ?? 0) as 0 | 1; }

  create() {
    this.board = this.add.graphics();
    this.marks = this.add.graphics().setDepth(3);
    this.dice = this.add.graphics().setDepth(4);
    this.previousTurn = this.view ? backgammonTurn(this.view) : null;
    this.boardRevision = this.context.detail().stateRevision;
    this.controlling = this.context.detail().you.controlling;
    this.input.on("pointerdown", this.pointerDown, this);
    this.input.on("pointermove", this.pointerMove, this);
    this.input.on("pointerup", this.pointerUp, this);
    this.input.on("pointerupoutside", this.cancelDrag, this);
    this.layout(this.scale.width, this.scale.height);
    bindScene(this, this.context, {
      update: (update) => this.receive(update),
      theme: () => this.layout(this.scale.width, this.scale.height),
      resize: (width, height) => this.layout(width, height),
    });
  }

  // Geometry: 6 point columns, the bar, 6 more points and the tray, with the viewer's home board bottom right.

  private layout(width: number, height: number) {
    this.ratio = (this.registry.get("pixelRatio") as number | undefined) ?? this.ratio;
    const padding = 8 * this.ratio;
    const columns = 14.2;
    const rows = 11.2;
    const column = Math.max(4, Math.min((width - padding * 2) / columns, (height - padding * 2) / rows));
    const boardWidth = column * columns;
    const boardHeight = column * rows;
    this.geometry = { x: (width - boardWidth) / 2, y: (height - boardHeight) / 2, column, height: boardHeight, checker: column * 0.9,
      trayWidth: column * 1.2 };
    this.drawBoard();
    this.sync([], false);
  }

  /** Display slot 0-23 for a point: the viewer's own points 1-24 run from bottom right around to top right. */
  private slot(index: number) { return this.viewer === 0 ? index : 23 - index; }

  private pointColumn(index: number) {
    const slot = this.slot(index);
    if (slot <= 5) return 12 - slot;
    if (slot <= 11) return 11 - slot;
    if (slot <= 17) return slot - 12;
    return slot - 11;
  }

  private columnX(column: number) { return this.geometry.x + column * this.geometry.column + this.geometry.column / 2; }
  private isBottom(index: number) { return this.slot(index) <= 11; }

  /** The screen position of the checker at `position` in a stack, squeezing tall stacks to fit the point. */
  private stackPosition(location: Location, position: number, count: number) {
    const { y, height, checker, column, trayWidth } = this.geometry;
    const pointLength = height * 0.42;
    const step = count > 5 ? Math.min(checker, (pointLength - checker) / (count - 1)) : checker;
    if (typeof location === "number") {
      const x = this.columnX(this.pointColumn(location));
      return this.isBottom(location) ? { x, y: y + height - checker / 2 - position * step } : { x, y: y + checker / 2 + position * step };
    }
    const own = location.endsWith(String(this.viewer));
    if (location.startsWith("bar")) {
      const x = this.columnX(6);
      const middle = y + height / 2;
      return { x, y: own ? middle + checker * 0.9 + position * Math.min(checker, step) : middle - checker * 0.9 - position * Math.min(checker, step) };
    }
    // Borne-off checkers lie flat in the tray, the viewer's at the bottom.
    const x = this.geometry.x + 13 * column + trayWidth / 2;
    const slab = Math.min(checker * 0.32, (height * 0.42) / 15);
    return own ? { x, y: y + height - slab / 2 - position * slab } : { x, y: y + slab / 2 + position * slab };
  }

  private colours() {
    const theme = this.context.theme();
    return {
      light: mix(0xf3efe4, theme.surface, 0.08),
      dark: mix(0x30343a, theme.surface, 0.15),
      felt: mix(theme.surface, theme.primary, theme.dark ? 0.08 : 0.05),
      pointA: mix(theme.surface, theme.primary, theme.dark ? 0.45 : 0.35),
      pointB: mix(theme.surface, theme.accent, theme.dark ? 0.4 : 0.45),
    };
  }

  private drawBoard() {
    const theme = this.context.theme();
    const { x, y, column, height, trayWidth } = this.geometry;
    const colours = this.colours();
    const width = column * 13;
    this.board.clear();
    this.board.fillStyle(colours.felt, 1).fillRoundedRect(x, y, width, height, 6 * this.ratio);
    this.board.lineStyle(2 * this.ratio, theme.border, 1).strokeRoundedRect(x, y, width, height, 6 * this.ratio);
    this.board.fillStyle(theme.muted, 1).fillRect(x + 6 * column, y, column, height);
    this.board.fillStyle(theme.muted, 1).fillRoundedRect(x + 13 * column, y, trayWidth, height, 6 * this.ratio);
    for (const label of this.labels) label.destroy();
    this.labels = [];
    const pointLength = height * 0.42;
    const fontSize = Math.max(8 * this.ratio, column * 0.3);
    for (let index = 0; index < 24; index++) {
      const centre = this.columnX(this.pointColumn(index));
      const half = column * 0.46;
      const bottom = this.isBottom(index);
      const base = bottom ? y + height : y;
      const tip = bottom ? base - pointLength : base + pointLength;
      this.board.fillStyle(this.slot(index) % 2 ? colours.pointA : colours.pointB, 1)
        .fillTriangle(centre - half, base, centre + half, base, centre, tip);
      // The viewer's own point numbers, small, at each point's base.
      this.labels.push(this.add.text(centre, bottom ? tip - fontSize * 0.2 : tip + fontSize * 0.2, String(pointNumber(this.viewer, index)), {
        fontFamily: theme.font, fontSize: `${fontSize}px`, color: cssColor(theme.mutedText) }).setOrigin(0.5, bottom ? 1 : 0).setAlpha(0.7));
    }
  }

  /**
   * Matches the checkers on screen to the authoritative position. Live steps move the same checker objects so they
   * glide from point to point; anything else is reconciled by count.
   */
  private sync(steps: (Step & { side: 0 | 1 })[], animate: boolean) {
    const view = this.view;
    if (!view) return;
    for (const { from, to, hit, side } of steps) {
      const source = this.checkers.get(fromLocation(from, side))!;
      const index = source.findLastIndex((checker) => checker.side === side);
      if (index < 0) continue;
      const [moving] = source.splice(index, 1);
      const target = this.checkers.get(toLocation(to, side))!;
      if (hit) {
        const blot = target.findIndex((checker) => checker.side !== side);
        if (blot >= 0) this.checkers.get(barOf((1 - side) as 0 | 1))!.push(...target.splice(blot, 1));
      }
      target.push(moving!);
    }
    const colours = this.colours();
    const theme = this.context.theme();
    for (const location of locations) {
      const [side, count] = this.wanted(view, location);
      const stack = this.checkers.get(location)!;
      for (let index = stack.length - 1; index >= 0; index--) {
        if (stack[index]!.side !== side || stack.length > count) stack.splice(index, 1)[0]!.destroy();
      }
      while (stack.length < count) {
        const start = this.stackPosition(location, stack.length, count);
        const checker = this.add.circle(start.x, start.y, this.geometry.checker / 2, 0) as Checker;
        checker.side = side!;
        stack.push(checker);
      }
      stack.forEach((checker, position) => {
        const { x, y } = this.stackPosition(location, position, count);
        const off = typeof location === "string" && location.startsWith("off");
        checker.setFillStyle(checker.side === 0 ? colours.light : colours.dark, 1)
          .setStrokeStyle(Math.max(1, 1.5 * this.ratio), checker.side === 0 ? colours.dark : colours.light, 0.9)
          .setRadius(this.geometry.checker / 2).setScale(1, off ? 0.3 : 1).setDepth(2 + position * 0.001);
        if (this.drag?.checker === checker) return;
        this.tweens.killTweensOf(checker);
        if (animate && !theme.reducedMotion && (checker.x !== x || checker.y !== y)) {
          this.tweens.add({ targets: checker, x, y, duration: 220, ease: "Cubic.easeOut" });
        } else checker.setPosition(x, y);
      });
    }
    this.drawMarks();
    this.drawDice();
  }

  private wanted(view: BackgammonView, location: Location): [0 | 1 | null, number] {
    if (typeof location === "number") {
      const value = view.points[location] ?? 0;
      return [value > 0 ? 0 : value < 0 ? 1 : null, Math.abs(value)];
    }
    const side = Number(location.at(-1)) as 0 | 1;
    return [side, location.startsWith("bar") ? view.bar[side] : view.off[side]];
  }

  // Input

  private steps(): Step[] {
    const view = this.view;
    const detail = this.context.detail();
    if (!view || !detail.you.controlling || this.context.seat !== view.turn || view.phase !== "move") return [];
    return view.legalSteps;
  }

  private locationAt(pointerX: number, pointerY: number): Location | null {
    const { x, y, column, height, trayWidth } = this.geometry;
    if (pointerY < y || pointerY > y + height) return null;
    const offset = pointerX - x;
    if (offset >= 13 * column && offset <= 13 * column + trayWidth) return offOf(this.viewer);
    const columnIndex = Math.floor(offset / column);
    if (columnIndex < 0 || columnIndex > 12) return null;
    if (columnIndex === 6) return barOf(this.viewer);
    const bottom = pointerY > y + height / 2;
    for (let index = 0; index < 24; index++) {
      if (this.pointColumn(index) === columnIndex && this.isBottom(index) === bottom) return index;
    }
    return null;
  }

  private stepsFrom(location: Location) {
    const side = this.viewer;
    return this.steps().filter(({ from }) => fromLocation(from, side) === location);
  }

  /** The step from one place to another, using the smallest die that works so larger dice stay available. */
  private stepBetween(from: Location, to: Location) {
    const side = this.viewer;
    return this.stepsFrom(from).filter((step) => toLocation(step.to, side) === to).sort((a, b) => a.die - b.die)[0];
  }

  private diceArea() {
    const { x, y, column, height } = this.geometry;
    return { x: x + 9.5 * column, y: y + height / 2, width: column * 2.6, height: column * 1.3 };
  }

  private pointerDown(pointer: Phaser.Input.Pointer) {
    if (this.lock.locked || this.drag || !pointer.primaryDown) return;
    const area = this.diceArea();
    const view = this.view;
    if (view && Math.abs(pointer.x - area.x) < area.width / 2 && Math.abs(pointer.y - area.y) < area.height / 2 &&
        this.context.detail().you.controlling && this.context.seat === view.turn) {
      if (view.phase === "roll") { this.send({ type: "roll" }); return; }
      if (view.canEndTurn) { this.send({ type: "endTurn" }); return; }
    }
    const location = this.locationAt(pointer.x, pointer.y);
    if (location === null) { this.select(null); return; }
    if (this.selected !== null && location !== this.selected) {
      const step = this.stepBetween(this.selected, location);
      if (step) { this.play(step); return; }
    }
    if (!this.stepsFrom(location).length) {
      if (this.selected !== null) this.context.sound("invalid");
      this.select(null);
      return;
    }
    this.select(location);
    const stack = this.checkers.get(location)!;
    const checker = stack.findLast((entry) => entry.side === this.viewer);
    if (checker) this.drag = { checker, from: location, pointerId: pointer.id, startX: pointer.x, startY: pointer.y, moved: false };
  }

  private pointerMove(pointer: Phaser.Input.Pointer) {
    const drag = this.drag;
    if (!drag || drag.pointerId !== pointer.id || !pointer.isDown) return;
    if (!drag.moved && Math.hypot(pointer.x - drag.startX, pointer.y - drag.startY) < 6 * this.ratio) return;
    drag.moved = true;
    this.tweens.killTweensOf(drag.checker);
    drag.checker.setPosition(pointer.x, pointer.y).setDepth(5);
  }

  private pointerUp(pointer: Phaser.Input.Pointer) {
    const drag = this.drag;
    if (!drag || drag.pointerId !== pointer.id) return;
    this.drag = null;
    if (pointer.wasCanceled) {
      this.sync([], false);
      return;
    }
    if (!drag.moved) return;
    const target = this.locationAt(pointer.x, pointer.y);
    const step = target !== null ? this.stepBetween(drag.from, target) : undefined;
    if (step) this.play(step);
    else this.sync([], true);
  }

  private cancelDrag(pointer: Phaser.Input.Pointer) {
    if (this.drag?.pointerId !== pointer.id) return;
    this.drag = null;
    this.selected = null;
    this.sync([], false);
  }

  private select(location: Location | null) {
    if (location !== null && location !== this.selected) this.context.sound("select");
    this.selected = location;
    this.drawMarks();
  }

  private play(step: Step) {
    this.selected = null;
    // Only the authoritative position is reconciled. An optimistic move here would immediately be
    // trimmed back to the old counts by sync(), and the confirmed event provides the animation.
    this.send({ type: "move", from: step.from, to: step.to, die: step.die });
  }

  private send(action: BackgammonAction) {
    const release = this.lock.hold();
    void this.context.submit(action).finally(release);
  }

  // Feedback

  private drawMarks() {
    const theme = this.context.theme();
    this.marks.clear();
    const view = this.view;
    if (!view) return;
    const { checker } = this.geometry;
    const side = this.viewer;
    // Points a checker can leave from get a soft ring; the selected one and its destinations stand out.
    for (const from of new Set(this.steps().map((step) => fromLocation(step.from, side)))) {
      const stack = this.checkers.get(from)!;
      const top = this.stackPosition(from, Math.max(0, stack.length - 1), stack.length || 1);
      const selected = from === this.selected;
      this.marks.lineStyle(Math.max(2, 2.5 * this.ratio), selected ? theme.primary : theme.accent, selected ? 1 : 0.7)
        .strokeCircle(top.x, top.y, checker / 2 + 2 * this.ratio);
    }
    if (this.selected !== null) {
      for (const step of this.stepsFrom(this.selected)) {
        const target = toLocation(step.to, side);
        const stack = this.checkers.get(target)!;
        const own = stack.filter((entry) => entry.side === side).length;
        const spot = this.stackPosition(target, own, own + 1);
        this.marks.fillStyle(theme.primary, 0.45).fillCircle(spot.x, spot.y, checker * 0.28);
      }
    }
    // The doubling cube sits on the bar when centred and moves to its owner's side when taken.
    const cubeSize = checker * 0.85;
    const cubeX = this.columnX(6);
    const middle = this.geometry.y + this.geometry.height / 2;
    const cubeY = view.cube.owner === null ? middle : view.cube.owner === side ? middle + this.geometry.height * 0.34 : middle - this.geometry.height * 0.34;
    if (view.cubeEnabled) {
      this.marks.fillStyle(theme.surface, 1).fillRoundedRect(cubeX - cubeSize / 2, cubeY - cubeSize / 2, cubeSize, cubeSize, 4 * this.ratio);
      this.marks.lineStyle(1.5 * this.ratio, view.crawford ? theme.mutedText : theme.text, 1)
        .strokeRoundedRect(cubeX - cubeSize / 2, cubeY - cubeSize / 2, cubeSize, cubeSize, 4 * this.ratio);
      this.cubeLabel ??= this.add.text(0, 0, "", { fontFamily: theme.font, fontStyle: "bold" }).setOrigin(0.5).setDepth(4);
      this.cubeLabel.setText(String(view.cube.value === 1 ? 64 : view.cube.value)).setPosition(cubeX, cubeY)
        .setFontSize(cubeSize * 0.45).setColor(cssColor(theme.text));
    }
  }

  private cubeLabel: Phaser.GameObjects.Text | undefined;

  private drawDice() {
    const theme = this.context.theme();
    const view = this.view;
    this.dice.clear();
    if (!view) return;
    const faces = this.tumbling ?? view.dice;
    const area = this.diceArea();
    const size = this.geometry.column * 1.35;
    const myRoll = this.context.seat === view.turn && this.context.detail().you.controlling;
    if (!faces) {
      // Two empty die outlines invite the player to roll.
      if (view.phase === "roll" && myRoll) {
        for (const offset of [-0.62, 0.62]) {
          const x = area.x + offset * size;
          this.dice.lineStyle(2 * this.ratio, theme.primary, 0.9).strokeRoundedRect(x - size / 2, area.y - size / 2, size, size, size * 0.18);
          this.dice.fillStyle(theme.primary, 0.9).fillCircle(x, area.y, size * 0.09);
        }
      }
      return;
    }
    const used = this.tumbling ? [] : this.usedDice(view);
    faces.forEach((face, index) => {
      const x = area.x + (index === 0 ? -0.62 : 0.62) * size;
      const faded = used[index] ? 0.35 : 1;
      const body = view.turn === 0 ? 0xf3efe4 : 0x30343a;
      const pip = view.turn === 0 ? 0x26292d : 0xece7da;
      // Drop shadow for depth.
      this.dice.fillStyle(0x000000, 0.22 * faded).fillRoundedRect(x - size / 2 + 2 * this.ratio, area.y - size / 2 + 3 * this.ratio, size, size, size * 0.18);
      this.dice.fillStyle(body, faded).fillRoundedRect(x - size / 2, area.y - size / 2, size, size, size * 0.18);
      this.dice.lineStyle(1.5 * this.ratio, theme.border, faded).strokeRoundedRect(x - size / 2, area.y - size / 2, size, size, size * 0.18);
      // Highlight edge.
      this.dice.lineStyle(1 * this.ratio, 0xffffff, 0.18 * faded).strokeRoundedRect(x - size / 2 + 1 * this.ratio, area.y - size / 2 + 1 * this.ratio, size - 2 * this.ratio, size - 2 * this.ratio, size * 0.16);
      const offsets: Record<number, [number, number][]> = {
        1: [[0, 0]], 2: [[-1, -1], [1, 1]], 3: [[-1, -1], [0, 0], [1, 1]], 4: [[-1, -1], [1, -1], [-1, 1], [1, 1]],
        5: [[-1, -1], [1, -1], [0, 0], [-1, 1], [1, 1]], 6: [[-1, -1], [1, -1], [-1, 0], [1, 0], [-1, 1], [1, 1]],
      };
      for (const [dx, dy] of offsets[face] ?? []) this.dice.fillStyle(pip, faded).fillCircle(x + dx * size * 0.25, area.y + dy * size * 0.25, size * 0.095);
    });
  }

  /** Which of the two dice are used up, for dimming them. Doubles dim once all four moves are made. */
  private usedDice(view: BackgammonView) {
    if (!view.dice || view.phase !== "move") return [false, false];
    if (view.dice[0] === view.dice[1]) return [view.remaining.length < 3, view.remaining.length < 1];
    return view.dice.map((die) => !view.remaining.includes(die));
  }

  /** Cosmetic tumbling faces; the dice drawn at the end are always the server's. */
  private tumble() {
    this.tumbleTimer?.remove();
    if (this.context.theme().reducedMotion) return;
    let frames = 12;
    this.tumbleTimer = this.time.addEvent({ delay: 45, repeat: frames - 1, callback: () => {
      frames--;
      this.tumbling = frames > 0 ? [1 + Math.floor(Math.random() * 6), 1 + Math.floor(Math.random() * 6)] : null;
      if (!frames) this.context.sound("diceLand");
      this.drawDice();
    } });
    this.tumbling = [1 + Math.floor(Math.random() * 6), 1 + Math.floor(Math.random() * 6)];
  }

  private receive({ detail, events, live }: ActivityUpdate<BackgammonView>) {
    // Lobby, spectator and connection revisions do not alter the board. Leave an active gesture alone.
    if (live && detail.stateRevision === this.boardRevision && detail.you.controlling === this.controlling && !events.length) return;
    this.boardRevision = detail.stateRevision;
    this.controlling = detail.you.controlling;
    this.selected = null;
    this.drag = null;
    if (!live) {
      this.tumbleTimer?.remove();
      this.tumbleTimer = null;
      this.tumbling = null;
    }
    const steps: (Step & { side: 0 | 1 })[] = [];
    if (live) {
      for (const event of events) {
        switch (event.type) {
          case "roll":
          case "openingRoll":
            this.context.sound("dice");
            this.tumble();
            break;
          case "move": {
            const step = event as unknown as Step & { seat: 0 | 1 };
            steps.push({ ...step, side: step.seat });
            this.context.sound(step.hit ? "hit" : step.to === "off" ? "bearOff" : "move");
            break;
          }
          case "doubleOffered": case "doubleAccepted": case "doubleRefused":
            this.context.sound("cube");
            break;
          case "noMoves":
            this.context.sound("invalid");
            break;
          case "gameOver":
            if (!detail.result) this.context.sound(detail.you.seat === null || event.winner === detail.you.seat ? "gameWon" : "gameLost");
            break;
          case "newGame":
          case "started":
            this.context.sound("gameStart");
            break;
          case "finished": {
            const sound = outcomeSound(detail);
            if (sound) this.context.sound(sound);
            break;
          }
        }
      }
    }
    const turn = detail.view ? backgammonTurn(detail.view) : null;
    if (live && !detail.result && turnArrived(this.previousTurn, turn, detail.you.seat)) this.context.sound("turn");
    this.previousTurn = turn;
    this.sync(steps, live);
  }
}

export const Scene = BackgammonScene;
