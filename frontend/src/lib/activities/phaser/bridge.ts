import type { ActivityDetail, ActivityGameEvent } from "korero-chat/source";
import type { GameSounds } from "../audio/types";
import type { BoardTheme } from "./theme";

/** A new authoritative state for a scene. */
export interface ActivityUpdate<View> {
  detail: ActivityDetail<View>;
  /** Events of this revision. Empty unless `live`. */
  events: ActivityGameEvent[];
  /**
   * Whether this is the revision right after the previous one the scene saw, so its events just happened.
   * Snapshots after a reconnect, a return from chat or a missed update are not live: draw them without animation or sound.
   */
  live: boolean;
}

/**
 * Everything a game scene may use. Scenes get no access to the connection, credentials or other activities:
 * they read the state they are given and submit actions, and the server decides what happens.
 */
export interface SceneContext<View, Action> {
  readonly gameId: string;
  /** The viewer's seat, or null for spectators. */
  readonly seat: number | null;
  detail(): ActivityDetail<View>;
  /** Calls `listener` with each later state. Returns a function that stops it. */
  subscribe(listener: (update: ActivityUpdate<View>) => void): () => void;
  /** Sends an action. Resolves false when the server rejects it; the scene then receives the authoritative state again. */
  submit(action: Action): Promise<boolean>;
  sound(name: string): void;
  theme(): BoardTheme;
  onTheme(listener: (theme: BoardTheme) => void): () => void;
  /** The server's clock, estimated from when the last state arrived, for showing game clocks. */
  serverNow(): number;
  /** Reads a status change aloud to screen reader users. */
  announce(message: string): void;
}

export interface BridgeOptions<Action> {
  submit(action: Action, stateRevision: number): Promise<number>;
  /** Fetches the authoritative state after a rejected action. */
  resync(): Promise<void>;
  sounds: GameSounds;
  theme: BoardTheme;
  announce(message: string): void;
  clock?: () => number;
}

/** Whether `next` directly follows `previous`, so its events are new rather than history. */
export function isLive(previous: ActivityDetail | null | undefined, next: ActivityDetail) {
  return Boolean(previous && previous.id === next.id && next.revision === previous.revision + 1);
}

/**
 * Connects one activity's state to one scene. It is created per open activity view and disposed with it, so
 * events never leak between activities or servers.
 */
export class ActivityBridge<View = unknown, Action = unknown> {
  private current: ActivityDetail<View>;
  private readonly listeners = new Set<(update: ActivityUpdate<View>) => void>();
  private readonly themeListeners = new Set<(theme: BoardTheme) => void>();
  private themeValue: BoardTheme;
  private clockOffset: number;
  private disposed = false;
  private readonly clock: () => number;

  constructor(detail: ActivityDetail<View>, private readonly options: BridgeOptions<Action>) {
    this.current = detail;
    this.themeValue = options.theme;
    this.clock = options.clock ?? Date.now;
    this.clockOffset = detail.serverTime - this.clock();
  }

  get detail() { return this.current; }
  get isDisposed() { return this.disposed; }

  /** Delivers a newer state. Older or repeated states are ignored. */
  push(next: ActivityDetail<View>) {
    if (this.disposed || next.id !== this.current.id || next.revision <= this.current.revision) return;
    const live = isLive(this.current, next);
    this.current = next;
    this.clockOffset = next.serverTime - this.clock();
    const update = { detail: next, events: live ? next.events : [], live };
    for (const listener of [...this.listeners]) listener(update);
  }

  setTheme(theme: BoardTheme) {
    this.themeValue = theme;
    for (const listener of [...this.themeListeners]) listener(theme);
  }

  context(): SceneContext<View, Action> {
    const bridge = this;
    return {
      gameId: this.current.gameId,
      seat: this.current.you.seat,
      detail: () => bridge.current,
      subscribe(listener) {
        bridge.listeners.add(listener);
        return () => { bridge.listeners.delete(listener); };
      },
      submit: (action) => this.submit(action),
      sound: (name) => { if (!this.disposed) this.options.sounds.play(name); },
      theme: () => this.themeValue,
      onTheme(listener) {
        bridge.themeListeners.add(listener);
        return () => { bridge.themeListeners.delete(listener); };
      },
      serverNow: () => this.clock() + this.clockOffset,
      announce: (message) => { if (!this.disposed) this.options.announce(message); },
    };
  }

  private async submit(action: Action) {
    if (this.disposed) return false;
    const targetRevision = this.current.revision;
    try {
      const result = await this.options.submit(action, this.current.stateRevision);
      if (this.disposed) return false;
      if (result > targetRevision) await this.waitForRevision(result);
      return true;
    } catch {
      if (this.disposed) return false;
      this.options.sounds.play("invalid");
      await this.options.resync().catch(() => {});
      // Re-deliver the authoritative state so the scene drops any optimistic change.
      if (!this.disposed) for (const listener of [...this.listeners]) listener({ detail: this.current, events: [], live: false });
      return false;
    }
  }

  private waitForRevision(target: number) {
    return new Promise<void>((resolve) => {
      const timer = setTimeout(() => resolve(), 1500);
      const stop = this.context().subscribe(() => {
        if (this.current.revision >= target) {
          stop();
          clearTimeout(timer);
          resolve();
        }
      });
      if (this.current.revision >= target) {
        stop();
        clearTimeout(timer);
        resolve();
      }
    });
  }

  dispose() {
    this.disposed = true;
    this.listeners.clear();
    this.themeListeners.clear();
  }
}
