import { expectedPlayback, type MediaSource, type WatchItem, type WatchView } from "../../../../sdk/src/watch-party";
import { fail } from "../../security/errors";
import { socialCapabilities, type GameDefinition } from "../types";
import { choice, integer, number, record } from "./input";
import { mediaSource } from "./media";

const controlModes = ["everyone", "organiser"] as const;
const maxPosition = 7 * 24 * 60 * 60;
type Settings = Pick<WatchView, "controls" | "additions">;
type State = Omit<WatchView, "controllerId" | "maxUrlBytes"> & { nextId: number };
type Action = { type: "permissions"; settings: Settings } | { type: "sponsorBlock"; enabled: boolean } |
  { type: "add"; source: MediaSource } |
  { type: "remove" | "playItem"; id: number } | { type: "move"; id: number; index: number; queueRevision: number } |
  { type: "clear"; queueRevision: number } |
  ({ generation: number } & ({ type: "play" | "pause" | "skip" | "previous" } |
    { type: "seek"; position: number } | { type: "skipSponsor"; start: number; end: number; seekRevision: number } |
    { type: "rate"; rate: number } | { type: "ended"; duration: number }));

function settings(input: unknown): Settings {
  const value = record(input ?? {});
  return { controls: choice(value.controls ?? "organiser", controlModes), additions: choice(value.additions ?? "everyone", controlModes) };
}

function load(state: State, current: number | null, timestamp: number, status: State["status"]): State {
  return { ...state, current, generation: state.generation + 1, position: 0, rate: 1, timestamp, status };
}

export function watchParty(limits: { social_participants: number; watch_queue: number; watch_url_bytes: number }): GameDefinition<State, Action, WatchView, Settings> {
  return {
    id: "watch-party", version: 1, minPlayers: 1, maxPlayers: limits.social_participants,
    metadata: { name: "Watch Party", description: "Watch videos together", category: "social", mode: "realTime", spectators: true, settings: [] },
    capabilities: socialCapabilities,
    validateSettings: settings,
    validateAction(input) {
      const a = record(input);
      switch (a.type) {
        case "permissions": return { type: a.type, settings: settings(a.settings) };
        case "sponsorBlock": {
          if (typeof a.enabled !== "boolean") fail("INVALID_REQUEST");
          return { type: a.type, enabled: a.enabled };
        }
        case "add": return { type: a.type, source: mediaSource(a.url, limits.watch_url_bytes) };
        case "remove": case "playItem": return { type: a.type, id: integer(a.id, 1, Number.MAX_SAFE_INTEGER) };
        case "move": return { type: a.type, id: integer(a.id, 1, Number.MAX_SAFE_INTEGER), index: integer(a.index, 0, limits.watch_queue - 1),
          queueRevision: integer(a.queueRevision, 0, Number.MAX_SAFE_INTEGER) };
        case "clear": return { type: a.type, queueRevision: integer(a.queueRevision, 0, Number.MAX_SAFE_INTEGER) };
      }
      const generation = integer(a.generation, 0, Number.MAX_SAFE_INTEGER);
      switch (a.type) {
        case "play": case "pause": case "skip": case "previous": return { type: a.type, generation };
        case "seek": return { type: a.type, generation, position: number(a.position, 0, maxPosition) };
        case "skipSponsor": {
          const start = number(a.start, 0, maxPosition);
          const end = number(a.end, start, maxPosition);
          if (end === start) fail("INVALID_REQUEST");
          return { type: a.type, generation, start, end, seekRevision: integer(a.seekRevision, 0, Number.MAX_SAFE_INTEGER) };
        }
        case "rate": return { type: a.type, generation, rate: number(a.rate, 0.25, 2) };
        case "ended": return { type: a.type, generation, duration: number(a.duration, 0.1, maxPosition) };
        default: return fail("INVALID_REQUEST");
      }
    },
    create(options, _players, { now }) {
      return { ...options, skipSponsors: true, queue: [], current: null, nextId: 1, generation: 0, seekRevision: 0, queueRevision: 0,
        status: "paused", rate: 1, position: 0, timestamp: now };
    },
    onAction(state, action, player, { now }, access) {
      if (!access) fail("INTERNAL");
      const controller = player.accountId === access.controllerId;
      const canControl = controller || state.controls === "everyone";
      if (action.type === "permissions") {
        if (!access.administer) fail("FORBIDDEN");
        return { ...state, ...action.settings };
      }
      if (action.type === "sponsorBlock") {
        if (!access.administer) fail("FORBIDDEN");
        return { ...state, skipSponsors: action.enabled };
      }
      if (action.type === "add") {
        if (state.additions !== "everyone" && !canControl) fail("FORBIDDEN");
        if (state.queue.length >= limits.watch_queue) fail("LIMIT");
        const item: WatchItem = { id: state.nextId, source: action.source, addedBy: player.accountId, addedByName: player.displayName };
        const next = { ...state, queue: [...state.queue, item], nextId: item.id + 1, queueRevision: state.queueRevision + 1 };
        return state.current === null ? load(next, item.id, now, "paused") : next;
      }
      const controllerOnly = action.type === "ended" || action.type === "skipSponsor";
      if (controllerOnly ? !controller : !canControl) fail("FORBIDDEN");
      if ("queueRevision" in action && action.queueRevision !== state.queueRevision) fail("CONFLICT");
      if ("generation" in action && action.generation !== state.generation) fail("CONFLICT");
      const index = state.queue.findIndex(({ id }) => id === state.current);
      if (action.type === "clear") return load({ ...state, queue: [], queueRevision: state.queueRevision + 1 }, null, now, "paused");
      if ("id" in action) {
        const at = state.queue.findIndex(({ id }) => id === action.id);
        if (at < 0) fail("NOT_FOUND");
        if (action.type === "playItem") return load(state, action.id, now, "playing");
        const queue = state.queue.slice();
        const [item] = queue.splice(at, 1);
        if (action.type === "move") queue.splice(action.index, 0, item!);
        const next = { ...state, queue, queueRevision: state.queueRevision + 1 };
        if (action.type === "remove" && state.current === action.id) {
          const current = queue[at]?.id ?? queue[at - 1]?.id ?? null;
          return load(next, current, now, current !== null && state.status === "playing" ? "playing" : "paused");
        }
        return next;
      }
      if (index < 0) fail("CONFLICT");
      const position = Math.min(maxPosition, expectedPlayback(state, now));
      const updated = { ...state, timestamp: now, position };
      switch (action.type) {
        case "play": return { ...updated, status: "playing", position: state.status === "ended" ? 0 : position,
          seekRevision: state.status === "ended" ? state.seekRevision + 1 : state.seekRevision };
        case "pause": return { ...updated, status: "paused" };
        case "seek": return { ...updated, position: action.position, seekRevision: state.seekRevision + 1,
          status: state.status === "ended" ? "paused" : state.status };
        case "skipSponsor":
          // Let a newer seek, pause, or setting change take precedence over an automatic skip.
          if (state.skipSponsors === false || state.queue[index]?.source.provider !== "youtube" || state.status !== "playing" ||
              state.seekRevision !== action.seekRevision || position < action.start - 0.35 || position >= action.end) return state;
          return { ...updated, position: action.end, seekRevision: state.seekRevision + 1 };
        case "rate": return { ...updated, rate: action.rate };
        case "previous": return load(state, state.queue[Math.max(0, index - 1)]!.id, now, "playing");
        case "skip": return state.queue[index + 1] ? load(state, state.queue[index + 1]!.id, now, "playing") : state;
        case "ended":
          if (state.status !== "playing" || Math.abs(position - action.duration) > 5) return state;
          return state.queue[index + 1] ? load(state, state.queue[index + 1]!.id, now, "playing")
            : { ...updated, status: "ended", position: action.duration };
      }
    },
    getView(state, _viewer, access) {
      const { nextId: _nextId, ...view } = state;
      return { ...view, skipSponsors: view.skipSponsors ?? true, controllerId: access?.controllerId ?? "", maxUrlBytes: limits.watch_url_bytes };
    },
    getResult: () => null,
  };
}
