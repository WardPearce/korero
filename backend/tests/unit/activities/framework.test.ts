import { afterEach, describe, expect, test } from "bun:test";
import { createContext, secureRandomInt } from "../../../src/activities/context";
import { ActivityManager, type CloseReason } from "../../../src/activities/manager";
import { bundledGames, GameRegistry } from "../../../src/activities/registry";
import { ActivitySession } from "../../../src/activities/session";
import { GamePayloadError, GameRuleError, type GameDefinition } from "../../../src/activities/types";

/** A tiny game with a secret per seat, to check projection, timers and the framework's bookkeeping. */
type State = { secrets: string[]; total: number; target: number; deadline: number | null; winner: number | null };
const counting: GameDefinition<State, { type: "add"; amount: number }, { mine: string | null; total: number; secretCount: number }, { target: number }> = {
  id: "counting",
  version: 1,
  minPlayers: 2,
  maxPlayers: 3,
  metadata: { name: "Counting", description: "", category: "party", mode: "turnBased", spectators: true, settings: [] },
  validateSettings(input) {
    const target = (input as { target?: unknown } | undefined)?.target ?? 10;
    if (typeof target !== "number" || target < 1 || target > 100) throw new GamePayloadError("Bad target");
    return { target };
  },
  validateAction(input) {
    const { type, amount } = (input ?? {}) as { type?: unknown; amount?: unknown };
    if (type !== "add" || typeof amount !== "number") throw new GamePayloadError();
    return { type, amount };
  },
  create({ target }, players, context) {
    return { secrets: players.map(({ seat }) => `secret-${seat}-${context.randomInt(1, 6)}`), total: 0, target, deadline: null, winner: null };
  },
  onAction(state, action, player, context) {
    if (action.amount > 5) throw new GameRuleError("Too much");
    const total = state.total + action.amount;
    context.emit({ type: "added", amount: action.amount });
    return { ...state, total, winner: total >= state.target ? player.seat : null, deadline: action.amount === 0 ? context.now + 1000 : null };
  },
  getView(state, viewer) {
    return { mine: viewer.kind === "player" ? state.secrets[viewer.seat] ?? null : null, total: state.total, secretCount: state.secrets.length };
  },
  getResult(state) {
    return state.winner === null ? null : { winners: [state.winner], draw: false, reason: "target" };
  },
  nextDeadline: (state) => state.deadline,
  onTick: (state) => ({ ...state, winner: 0, deadline: null }),
};

let now = 1_000;
const managers: ActivityManager[] = [];
afterEach(() => { for (const manager of managers.splice(0)) manager.closeAll("shutdown"); });

function setup(limits: Partial<ConstructorParameters<typeof ActivityManager>[1]> = {}, organise: (accountId: string) => boolean = () => true) {
  const changed: string[] = [];
  const closed: { id: string; reason: CloseReason }[] = [];
  const manager = new ActivityManager(new GameRegistry([counting]), { maxActivities: 4, maxSpectators: 2, perChannel: 1, inactivityMs: 60_000,
    graceMs: 5_000, ...limits }, {
    changed: (session) => changed.push(session.id),
    closed: (session, reason) => closed.push({ id: session.id, reason }),
    canOrganise: (_session, accountId) => organise(accountId),
  }, () => now, () => 3);
  managers.push(manager);
  return { manager, changed, closed };
}

const alice = { accountId: "alice", displayName: "Alice", connectionId: "c-alice" };
const bob = { accountId: "bob", displayName: "Bob", connectionId: "c-bob" };

function started(manager: ActivityManager) {
  const session = manager.create("room", "counting", alice, { target: 10 });
  manager.mutate(session, (at) => session.join(bob.accountId, bob.displayName, bob.connectionId, at));
  manager.mutate(session, (at) => { session.setReady("alice", true, at); session.setReady("bob", true, at); });
  manager.mutate(session, (at) => session.start(at));
  return session;
}

describe("activity framework", () => {
  test("the registry rejects duplicates and unknown configured games", () => {
    expect(() => new GameRegistry([counting, counting])).toThrow("Duplicate");
    expect(() => GameRegistry.select(bundledGames, ["checkers"])).toThrow("Unknown game");
    expect(GameRegistry.select(bundledGames, ["chess"]).list().map(({ id }) => id)).toEqual(["chess"]);
    expect(GameRegistry.select(bundledGames, []).list().map(({ id }) => id)).toEqual(["chess", "tic-tac-toe", "backgammon"]);
  });

  test("secure random integers stay in range and cover it", () => {
    const seen = new Set<number>();
    for (let index = 0; index < 600; index++) {
      const value = secureRandomInt(1, 6);
      expect(value).toBeGreaterThanOrEqual(1);
      expect(value).toBeLessThanOrEqual(6);
      seen.add(value);
    }
    expect(seen.size).toBe(6);
    expect(() => secureRandomInt(2, 1)).toThrow();
  });

  test("creating validates settings and enforces server and channel limits", () => {
    const { manager } = setup({ maxActivities: 2 });
    expect(() => manager.create("room", "counting", alice, { target: 500 })).toThrow("Bad target");
    expect(() => manager.create("room", "missing", alice, {})).toThrow("Resource not found");
    manager.create("room", "counting", alice, {});
    expect(() => manager.create("room", "counting", bob, {})).toThrow("already has an activity");
    manager.create("other", "counting", bob, {});
    expect(() => manager.create("third", "counting", { ...bob, accountId: "carol" }, {})).toThrow("as many activities");
  });

  test("starting needs enough ready players", () => {
    const { manager } = setup();
    const session = manager.create("room", "counting", alice, {});
    expect(session.startBlocker()).toBe("needPlayers");
    manager.mutate(session, (at) => session.join("bob", "Bob", "c-bob", at));
    expect(session.startBlocker()).toBe("notReady");
    expect(() => session.start(now)).toThrow("ready");
    manager.mutate(session, (at) => { session.setReady("alice", true, at); session.setReady("bob", true, at); });
    manager.mutate(session, (at) => session.start(at));
    expect(session.phase).toBe("playing");
    expect(() => session.join("carol", "Carol", "c-carol", now)).toThrow("already started");
  });

  test("changing settings unreadies everyone", () => {
    const { manager } = setup();
    const session = manager.create("room", "counting", alice, {});
    manager.mutate(session, (at) => session.setReady("alice", true, at));
    manager.mutate(session, (at) => session.configure({ target: 20 }, at));
    expect(session.seats[0]!.ready).toBe(false);
    expect(session.settings).toEqual({ target: 20 });
  });

  test("each viewer sees only their own private state", () => {
    const { manager } = setup();
    const session = started(manager);
    expect(session.view({ kind: "player", seat: 0 })).toMatchObject({ mine: "secret-0-3" });
    expect(session.view({ kind: "player", seat: 1 })).toMatchObject({ mine: "secret-1-3" });
    expect(session.view({ kind: "spectator" })).toMatchObject({ mine: null });
  });

  test("actions need the controlling connection and the current state revision, and run once", () => {
    const { manager } = setup();
    const session = started(manager);
    const revision = session.stateRevision;
    expect(() => session.act("carol", "c-carol", revision, "action-0001", { type: "add", amount: 1 }, now)).toThrow("Only players");
    expect(() => session.act("alice", "c-elsewhere", revision, "action-0002", { type: "add", amount: 1 }, now)).toThrow("another of your devices");
    expect(() => session.act("alice", "c-alice", revision - 1, "action-0003", { type: "add", amount: 1 }, now)).toThrow("board changed");
    expect(() => session.act("alice", "c-alice", revision, "action-0004", { type: "nope" }, now)).toThrow("Invalid request");
    expect(() => session.act("alice", "c-alice", revision, "action-0005", { type: "add", amount: 9 }, now)).toThrow("Too much");
    const applied = manager.mutate(session, (at) => session.act("alice", "c-alice", revision, "action-0006", { type: "add", amount: 2 }, at));
    expect(session.events).toEqual([{ type: "added", amount: 2 }]);
    // A retry is answered with the same revision and does not apply again.
    expect(manager.mutate(session, (at) => session.act("alice", "c-alice", revision, "action-0006", { type: "add", amount: 2 }, at))).toBe(applied);
    expect(session.view({ kind: "spectator" })).toMatchObject({ total: 2 });
  });

  test("spectators do not change the state revision players act on, and are limited", () => {
    const { manager } = setup({ maxSpectators: 1 });
    const session = started(manager);
    const revision = session.stateRevision;
    manager.mutate(session, (at) => session.spectate({ accountId: "carol", displayName: "Carol", connectionId: "c-carol" }, 1, at));
    expect(() => session.spectate({ accountId: "dave", displayName: "Dave", connectionId: "c-dave" }, 1, now)).toThrow("most spectators");
    expect(manager.mutate(session, (at) => session.act("alice", "c-alice", revision, "action-1000", { type: "add", amount: 1 }, at)))
      .toBeGreaterThan(revision);
  });

  test("a result finishes the game and a rematch returns to the lobby", () => {
    const { manager } = setup();
    const session = started(manager);
    manager.mutate(session, (at) => session.act("bob", "c-bob", session.stateRevision, "action-2000", { type: "add", amount: 5 }, at));
    manager.mutate(session, (at) => session.act("bob", "c-bob", session.stateRevision, "action-2001", { type: "add", amount: 5 }, at));
    expect(session.phase).toBe("finished");
    expect(session.result).toEqual({ winners: [1], draw: false, reason: "target" });
    expect(session.events.map(({ type }) => type)).toEqual(["added", "finished"]);
    manager.mutate(session, (at) => session.rematch(at));
    expect(session).toMatchObject({ phase: "lobby", state: null, games: 1 });
    expect(session.seats.every((seat) => !seat.ready)).toBe(true);
  });

  test("leaving during play forfeits by the game's rules or abandons it", () => {
    const { manager } = setup();
    const session = started(manager);
    manager.mutate(session, (at) => session.leave("alice", at));
    // The counting game has no onLeave, and one player is too few to continue.
    expect(session.result).toMatchObject({ reason: "abandoned" });
    expect(session.organiserId).toBe("bob");
  });

  test("the organiser hands over to someone allowed to organise", () => {
    const { manager } = setup({}, (accountId) => accountId !== "bob");
    const session = manager.create("room", "counting", alice, {});
    manager.mutate(session, (at) => session.join("bob", "Bob", "c-bob", at));
    manager.mutate(session, (at) => session.join("carol", "Carol", "c-carol", at));
    manager.mutate(session, (at) => session.leave("alice", at));
    expect(session.organiserId).toBe("carol");
  });

  test("an activity closes when its last player leaves", () => {
    const { manager, closed } = setup();
    const session = manager.create("room", "counting", alice, {});
    manager.mutate(session, (at) => session.leave("alice", at));
    expect(closed).toEqual([{ id: session.id, reason: "empty" }]);
    expect(manager.size).toBe(0);
    expect(() => manager.mutate(session, () => {})).toThrow("Resource not found");
  });

  test("players who drop out keep their seat for the grace period, then lose it", () => {
    const { manager } = setup();
    const session = started(manager);
    manager.mutate(session, (at) => session.away(1, at));
    expect(session.seats[1]).toMatchObject({ connectionId: null });
    now += 4_000;
    manager.sweep();
    manager.mutate(session, (at) => session.rebind(1, "c-bob-2", at));
    expect(session.seats[1]).toMatchObject({ connectionId: "c-bob-2", awaySince: null });
    manager.mutate(session, (at) => session.away(1, at));
    now += 5_000;
    manager.sweep();
    expect(session.seats[1]!.left).toBe(true);
    expect(session.phase).toBe("finished");
  });

  test("idle activities close and game deadlines tick on a timer", async () => {
    const { manager, closed } = setup({ inactivityMs: 10_000 });
    const session = started(manager);
    const originalNow = now;
    // An amount of zero sets a deadline one second away, which the timer resolves.
    manager.mutate(session, (at) => session.act("alice", "c-alice", session.stateRevision, "action-3000", { type: "add", amount: 0 }, at));
    now += 1_000;
    await Bun.sleep(1_050);
    expect(session.phase).toBe("finished");
    now = originalNow + 20_000;
    manager.sweep();
    expect(closed).toEqual([{ id: session.id, reason: "inactive" }]);
  });

  test("closing a channel ends its activities", () => {
    const { manager, closed } = setup();
    const session = manager.create("room", "counting", alice, {});
    manager.closeChannel("room", "channelRemoved");
    expect(closed).toEqual([{ id: session.id, reason: "channelRemoved" }]);
    expect(manager.inChannel("room")).toEqual([]);
  });

  test("events per transition are capped", () => {
    const context = createContext(0);
    for (let index = 0; index < 100; index++) context.emit({ type: "spam" });
    expect(context.events).toHaveLength(64);
  });

  test("sessions created directly reject bad settings", () => {
    expect(() => new ActivitySession("id", "room", counting, "alice", { target: "x" }, 0)).toThrow("Bad target");
  });
});
