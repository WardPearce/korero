import type { VoiceState } from "./client";

/** A sign-in failure that retrying cannot fix, such as a changed certificate or a missing password. */
export class NeedsAttentionError extends Error {}

/** The voice channel and presence to put back once a dropped connection returns. */
export interface Rejoin {
  channelId: string;
  muted: boolean;
  deafened: boolean;
  afk: boolean;
}

/** What to rejoin after losing a connection in this state, or null when it was not in voice. */
export function rejoinTarget(state: VoiceState): Rejoin | null {
  const snapshot = state.snapshot;
  const channelId = snapshot?.channelId;
  if (!snapshot || !channelId) return null;
  const member = snapshot.members.find(({ connectionId }) => connectionId === snapshot.connectionId);
  // AFK already shows as muted and deafened, so restoring it alone keeps the person's own choices when they come back.
  const afk = Boolean(member?.afk);
  return { channelId, afk, muted: !afk && Boolean(member?.muted), deafened: !afk && Boolean(member?.deafened) };
}

type Pending = { attempts: number; rejoin: Rejoin | null; timer?: ReturnType<typeof setTimeout>; running: boolean };

/**
 * Brings dropped servers back by themselves. Each drop retries `attempt` with growing delays until it succeeds, the
 * user disconnects the server (`cancel`), or it throws a `NeedsAttentionError`, which goes to `failed`.
 */
export class ServerReconnects {
  private readonly pending = new Map<string, Pending>();

  constructor(
    private readonly attempt: (origin: string, rejoin: Rejoin | null) => Promise<void>,
    private readonly failed: (origin: string, error: unknown) => void,
    private readonly delays = { first: 1000, max: 30_000 },
  ) {}

  has(origin: string) {
    return this.pending.has(origin);
  }

  /** Starts reconnecting. A drop while already reconnecting keeps the channel from the first drop. */
  start(origin: string, rejoin: Rejoin | null) {
    const previous = this.pending.get(origin);
    this.cancel(origin);
    const entry: Pending = { attempts: 0, rejoin: rejoin ?? previous?.rejoin ?? null, running: false };
    this.pending.set(origin, entry);
    this.schedule(origin, entry);
  }

  cancel(origin: string) {
    clearTimeout(this.pending.get(origin)?.timer);
    this.pending.delete(origin);
  }

  /** Retries every waiting server now, as when the network comes back. */
  retryNow() {
    for (const [origin, entry] of this.pending) {
      if (entry.running) continue;
      clearTimeout(entry.timer);
      entry.attempts = 0;
      void this.run(origin, entry);
    }
  }

  /** Retries as soon as the device is back online. Returns the cleanup, which also stops every reconnect. */
  watchNetwork() {
    const online = () => this.retryNow();
    window.addEventListener("online", online);
    return () => {
      window.removeEventListener("online", online);
      for (const origin of [...this.pending.keys()]) this.cancel(origin);
    };
  }

  private schedule(origin: string, entry: Pending) {
    const delay = Math.min(this.delays.max, this.delays.first * 2 ** entry.attempts);
    entry.attempts += 1;
    entry.timer = setTimeout(() => void this.run(origin, entry), delay);
  }

  private async run(origin: string, entry: Pending) {
    entry.timer = undefined;
    entry.running = true;
    try {
      await this.attempt(origin, entry.rejoin);
      if (this.pending.get(origin) === entry) this.pending.delete(origin);
    } catch (error) {
      if (this.pending.get(origin) !== entry) return;
      if (error instanceof NeedsAttentionError) {
        this.pending.delete(origin);
        this.failed(origin, error);
      } else this.schedule(origin, entry);
    } finally {
      entry.running = false;
    }
  }
}
