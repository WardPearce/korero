import { describe, expect, test } from "bun:test";
import type { ActivityDetail } from "korero-chat/source";
import { GameAudio, SoundGate, type AudioBackend, type Master, type Voices } from "../src/lib/activities/audio/engine";
import { clampGameVolume, defaultGameAudio, gameGain, readGameAudio, saveGameAudio } from "../src/lib/activities/audio/settings";
import { sharedSounds, soundBank } from "../src/lib/activities/audio/shared-sounds";
import { ActivityBridge, isLive } from "../src/lib/activities/phaser/bridge";
import { fitGrid, GridBoard, InputLock, outcomeSound, turnArrived } from "../src/lib/activities/phaser/board";
import { mix } from "../src/lib/activities/phaser/theme";
import { clockRemaining, formatClock, piecesFromFen, chessTurn, type ChessView } from "../src/lib/activities/games/chess/status";
import { backgammonTurn, pointNumber } from "../src/lib/activities/games/backgammon/status";
import { ticTacToeTurn } from "../src/lib/activities/games/tic-tac-toe/status";

const theme = { dark: true, background: 0, surface: 0, muted: 0, border: 0, text: 0, mutedText: 0, primary: 0, accent: 0, success: 0, danger: 0,
  warning: 0, font: "sans-serif", reducedMotion: false };

function detail(revision: number, patch: Partial<ActivityDetail> = {}): ActivityDetail {
  return { id: "activity", channelId: "c", gameId: "tic-tac-toe", gameVersion: 1, phase: "playing", revision, stateRevision: revision,
    organiserId: "a", settings: {}, players: [], spectators: [], spectatorCount: 0, you: { seat: 0, spectator: false, controlling: true },
    view: { revision }, result: null, events: [{ type: `event-${revision}` }], serverTime: 10_000, createdAt: 0, startedAt: 0, games: 0,
    startBlocker: null, permissions: { configure: false, start: false, rematch: false, join: false, spectate: false, end: false }, ...patch };
}

/** A fake audio backend that records what the engine builds and plays. */
function fakeBackend(options: { running?: boolean; failMaster?: boolean } = {}) {
  const record = { started: 0, masters: 0, masterGains: [] as number[], voices: 0, disposedVoices: 0, notes: [] as string[], released: 0 };
  let running = options.running ?? true;
  const backend: AudioBackend = {
    async start() { record.started++; running = true; },
    running: () => running,
    async createMaster(gain) {
      if (options.failMaster) throw new Error("No audio");
      record.masters++;
      record.masterGains.push(gain);
      const master: Master = { setGain: (value) => { record.masterGains.push(value); }, dispose() {} };
      return master;
    },
    createVoices() {
      record.voices++;
      const play = (kind: string) => (note: string) => { record.notes.push(`${kind}:${note}`); };
      const voices: Voices = { tone: play("tone"), bell: play("bell"), wood: play("wood"), noise: () => { record.notes.push("noise"); },
        releaseAll: () => { record.released++; }, dispose: () => { record.disposedVoices++; } };
      return voices;
    },
  };
  return { backend, record, stop: () => { running = false; } };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("game audio preferences", () => {
  test("default to a conservative 40% and survive bad storage", () => {
    expect(defaultGameAudio()).toEqual({ volume: 40, muted: false });
    expect(readGameAudio({ getItem: () => "{" })).toEqual(defaultGameAudio());
    expect(readGameAudio({ getItem: () => JSON.stringify({ volume: 250, muted: "yes" }) })).toEqual({ volume: 100, muted: false });
  });

  test("round-trip through storage", () => {
    const items = new Map<string, string>();
    const storage = { getItem: (key: string) => items.get(key) ?? null, setItem: (key: string, value: string) => { items.set(key, value); } };
    expect(saveGameAudio({ volume: 65, muted: true }, storage)).toBe(true);
    expect(readGameAudio(storage)).toEqual({ volume: 65, muted: true });
    expect(saveGameAudio({ volume: 1, muted: false }, { setItem: () => { throw new Error("full"); } })).toBe(false);
  });

  test("muting silences without losing the level; gain follows loudness", () => {
    expect(gameGain({ volume: 80, muted: true })).toBe(0);
    expect(gameGain({ volume: 100, muted: false })).toBe(1);
    expect(gameGain({ volume: 50, muted: false })).toBe(0.25);
    expect(clampGameVolume(-5)).toBe(0);
    expect(clampGameVolume(Number.NaN)).toBe(40);
  });
});

describe("game audio engine", () => {
  test("creates nothing until a sound plays, then shares one master across buses", async () => {
    const { backend, record } = fakeBackend();
    const audio = new GameAudio(async () => backend, { volume: 40, muted: false });
    const first = audio.createBus(soundBank());
    const second = audio.createBus(soundBank());
    expect(record.masters).toBe(0);
    first.play("move");
    second.play("select");
    await settle(); await settle();
    expect(record.masters).toBe(1);
    expect(record.voices).toBe(2);
    expect(record.notes.length).toBeGreaterThan(0);
    expect(record.masterGains[0]).toBeCloseTo(0.16);
  });

  test("volume and mute change only the master gain, immediately", async () => {
    const { backend, record } = fakeBackend();
    const audio = new GameAudio(async () => backend, { volume: 100, muted: false });
    audio.createBus(soundBank()).play("move");
    await settle(); await settle();
    audio.setSettings({ volume: 100, muted: true });
    audio.setSettings({ volume: 50, muted: false });
    await settle();
    expect(record.masterGains).toEqual([1, 0, 0.25]);
  });

  test("stays silent before audio is unlocked, and plays after", async () => {
    const { backend, record } = fakeBackend({ running: false });
    const audio = new GameAudio(async () => backend, defaultGameAudio());
    const bus = audio.createBus(soundBank());
    bus.play("move");
    await settle(); await settle();
    expect(record.notes).toEqual([]);
    audio.unlock();
    await settle(); await settle();
    bus.play("capture");
    await settle(); await settle();
    expect(record.started).toBe(1);
    expect(record.notes.length).toBeGreaterThan(0);
  });

  test("a failing audio backend never throws into the game", async () => {
    const { backend, record } = fakeBackend({ failMaster: true });
    const audio = new GameAudio(async () => backend, defaultGameAudio());
    const bus = audio.createBus(soundBank());
    expect(() => bus.play("move")).not.toThrow();
    await settle(); await settle();
    expect(record.notes).toEqual([]);
    const broken = new GameAudio(async () => { throw new Error("No Tone"); }, defaultGameAudio());
    expect(() => broken.createBus(soundBank()).play("move")).not.toThrow();
    expect(() => broken.unlock()).not.toThrow();
  });

  test("disposing a bus frees its instruments and forgets it; unknown sounds are ignored", async () => {
    const { backend, record } = fakeBackend();
    const audio = new GameAudio(async () => backend, defaultGameAudio());
    const bus = audio.createBus(soundBank());
    bus.play("no-such-sound");
    bus.play("move");
    await settle(); await settle();
    bus.stopAll();
    bus.dispose();
    bus.dispose();
    await settle();
    expect(record.released).toBe(1);
    expect(record.disposedVoices).toBe(1);
    expect(audio.activeBuses).toBe(0);
    bus.play("move");
    await settle();
    expect(record.voices).toBe(1);
  });

  test("repeated opening and closing does not accumulate instruments", async () => {
    const { backend, record } = fakeBackend();
    const audio = new GameAudio(async () => backend, defaultGameAudio());
    for (let index = 0; index < 20; index++) {
      const bus = audio.createBus(soundBank());
      bus.play("move");
      await settle(); await settle();
      bus.dispose();
      await settle();
    }
    expect(record.voices).toBe(20);
    expect(record.disposedVoices).toBe(20);
    expect(record.masters).toBe(1);
    expect(audio.activeBuses).toBe(0);
  });

  test("bursts of events are limited", () => {
    let now = 0;
    const gate = new SoundGate(() => now);
    expect(gate.allow("move")).toBe(true);
    expect(gate.allow("move")).toBe(false);
    now = 50;
    expect(gate.allow("move")).toBe(true);
    let allowed = 0;
    for (let index = 0; index < 50; index++) if (gate.allow(`sound-${index}`)) allowed++;
    expect(allowed).toBeLessThanOrEqual(9);
  });

  test("games can override shared sounds", () => {
    const custom = () => {};
    expect(soundBank({ move: custom }).move).toBe(custom);
    expect(soundBank().victory).toBe(sharedSounds.victory);
  });
});

describe("activity bridge", () => {
  const options = (overrides: Partial<ConstructorParameters<typeof ActivityBridge>[1]> = {}) => {
    const played: string[] = [];
    return { played, options: { submit: async () => 7, resync: async () => {}, sounds: { play: (sound: string) => { played.push(sound); }, stopAll() {} },
      theme, announce() {}, clock: () => 4_000, ...overrides } };
  };

  test("only the next revision is live; snapshots after a gap are drawn without events", () => {
    expect(isLive(detail(1), detail(2))).toBe(true);
    expect(isLive(detail(1), detail(3))).toBe(false);
    expect(isLive(detail(1), { ...detail(2), id: "other" })).toBe(false);
    expect(isLive(null, detail(2))).toBe(false);

    const bridge = new ActivityBridge(detail(1), options().options);
    const updates: { revision: number; live: boolean; events: number }[] = [];
    bridge.context().subscribe(({ detail: next, live, events }) => updates.push({ revision: next.revision, live, events: events.length }));
    bridge.push(detail(2));
    bridge.push(detail(2));
    bridge.push(detail(1));
    bridge.push(detail(5));
    expect(updates).toEqual([{ revision: 2, live: true, events: 1 }, { revision: 5, live: false, events: 0 }]);
  });

  test("a rejected action plays the invalid cue, resyncs and redelivers the authoritative state", async () => {
    let resynced = 0;
    const { played, options: bridgeOptions } = options({ submit: async () => { throw new Error("CONFLICT"); }, resync: async () => { resynced++; } });
    const bridge = new ActivityBridge(detail(3), bridgeOptions);
    const deliveries: boolean[] = [];
    bridge.context().subscribe(({ live }) => deliveries.push(live));
    expect(await bridge.context().submit({ type: "place", cell: 0 })).toBe(false);
    expect(played).toEqual(["invalid"]);
    expect(resynced).toBe(1);
    expect(deliveries).toEqual([false]);
  });

  test("actions carry the state revision and server time is estimated", async () => {
    const sent: number[] = [];
    const bridge = new ActivityBridge(detail(7, { stateRevision: 6 }), options({ submit: async (_action, revision) => { sent.push(revision); return 6; } }).options);
    expect(await bridge.context().submit({})).toBe(true);
    expect(sent).toEqual([6]);
    expect(bridge.context().serverNow()).toBe(10_000);
  });

  test("a disposed bridge delivers nothing, so closed activities cannot leak into new ones", async () => {
    const { played, options: bridgeOptions } = options();
    const bridge = new ActivityBridge(detail(1), bridgeOptions);
    let calls = 0;
    const context = bridge.context();
    context.subscribe(() => { calls++; });
    bridge.dispose();
    bridge.push(detail(2));
    context.sound("move");
    expect(await context.submit({})).toBe(false);
    expect(calls).toBe(0);
    expect(played).toEqual([]);
  });
});

describe("board utilities", () => {
  test("fit the largest grid into the area and centre it", () => {
    expect(fitGrid({ x: 0, y: 0, width: 800, height: 400 }, 8, 8, 8)).toEqual({ x: 208, y: 8, width: 384, height: 384, cell: 48 });
  });

  test("flipping turns the board around for the other player", () => {
    const layout = fitGrid({ x: 0, y: 0, width: 80, height: 80 }, 8, 8);
    const board = new GridBoard(layout, 8, 8);
    expect(board.cellAt(5, 75)).toEqual({ column: 0, row: 7 });
    board.flipped = true;
    expect(board.cellAt(5, 75)).toEqual({ column: 7, row: 0 });
    expect(board.center(7, 0)).toEqual({ x: 5, y: 75 });
    expect(board.cellAt(-1, 4)).toBeNull();
  });

  test("input locks release once per holder", () => {
    const lock = new InputLock();
    const release = lock.hold();
    const other = lock.hold();
    release();
    release();
    expect(lock.locked).toBe(true);
    other();
    expect(lock.locked).toBe(false);
  });

  test("outcome and turn sounds depend on the viewer", () => {
    expect(outcomeSound({ result: { winners: [0], draw: false }, you: { seat: 0 } })).toBe("victory");
    expect(outcomeSound({ result: { winners: [0], draw: false }, you: { seat: 1 } })).toBe("defeat");
    expect(outcomeSound({ result: { winners: [], draw: true }, you: { seat: null } })).toBe("draw");
    expect(outcomeSound({ result: { winners: [1], draw: false }, you: { seat: null } })).toBe("gameEnd");
    expect(turnArrived(1, 0, 0)).toBe(true);
    expect(turnArrived(0, 0, 0)).toBe(false);
    expect(turnArrived(1, 0, null)).toBe(false);
    expect(mix(0x000000, 0xffffff, 0.5)).toBe(0x808080);
  });
});

describe("game status helpers", () => {
  test("chess boards, turns and clocks", () => {
    const pieces = piecesFromFen("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1");
    expect(pieces.get("e4")).toEqual({ type: "p", colour: "w" });
    expect(pieces.get("e8")).toEqual({ type: "k", colour: "b" });
    expect(pieces.size).toBe(32);
    const view = { whiteSeat: 1, turn: "b", outcome: null, clock: { remaining: [60_000, 30_000], turnStartedAt: 1_000, running: "b", incrementMs: 0 } } as unknown as ChessView;
    expect(chessTurn(view)).toBe(0);
    expect(clockRemaining(view, "b", 6_000)).toBe(25_000);
    expect(clockRemaining(view, "w", 6_000)).toBe(60_000);
    expect(formatClock(65_000)).toBe("1:05");
    expect(formatClock(9_400)).toBe("0:09.4");
  });

  test("whose turn it is in tic-tac-toe and backgammon", () => {
    expect(ticTacToeTurn({ turn: 1, matchOver: false, roundOver: null })).toBe(1);
    expect(ticTacToeTurn({ turn: 1, matchOver: false, roundOver: { winner: 0 } })).toBeNull();
    expect(backgammonTurn({ turn: 0, phase: "doubleOffered" })).toBe(1);
    expect(backgammonTurn({ turn: 0, phase: "move" })).toBe(0);
    expect(backgammonTurn({ turn: 0, phase: "gameOver" })).toBeNull();
    expect(pointNumber(0, 0)).toBe(1);
    expect(pointNumber(1, 0)).toBe(24);
  });
});
