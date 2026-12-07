/** Limits how many tasks run at once; extra callers wait in order, up to `maxWaiting`. */
export class Semaphore {
  private active = 0;
  private readonly waiting: (() => void)[] = [];
  private readonly limit: number;
  private readonly maxWaiting: number;

  constructor(limit: number, maxWaiting = 16) {
    this.limit = limit;
    this.maxWaiting = maxWaiting;
  }

  get running() { return this.active; }
  get queued() { return this.waiting.length; }

  async use<T>(task: () => Promise<T>): Promise<T> {
    if (this.active >= this.limit) {
      if (this.waiting.length >= this.maxWaiting) throw new Error("Too many requests are already waiting. Try again shortly.");
      await new Promise<void>((done) => this.waiting.push(done));
    } else {
      this.active++;
    }
    try {
      return await task();
    } finally {
      const next = this.waiting.shift();
      if (next) next();
      else this.active--;
    }
  }
}

/** A sliding-window limit per key, such as extraction requests per account per minute. */
export class RateLimiter {
  private readonly hits = new Map<string, number[]>();
  private readonly limit: number;
  private readonly windowMs: number;
  private readonly now: () => number;

  constructor(limit: number, windowMs: number, now: () => number = Date.now) {
    this.limit = limit;
    this.windowMs = windowMs;
    this.now = now;
  }

  /** Records a hit and returns 0, or returns how many milliseconds remain until another is allowed. */
  take(key: string) {
    const now = this.now();
    const recent = (this.hits.get(key) ?? []).filter((time) => now - time < this.windowMs);
    if (recent.length >= this.limit) {
      this.hits.set(key, recent);
      return this.windowMs - (now - recent[0]!);
    }
    recent.push(now);
    this.hits.set(key, recent);
    if (this.hits.size > 1000) {
      for (const [entry, times] of this.hits) if (!times.some((time) => now - time < this.windowMs)) this.hits.delete(entry);
    }
    return 0;
  }
}

export interface BackoffOptions {
  initialMs: number;
  maxMs: number;
  factor?: number;
  /** Fraction of random spread added to each delay, 0–1. */
  jitter?: number;
}

/** Exponential backoff with jitter. `reset` after a success. */
export class Backoff {
  private attempt = 0;
  private readonly options: Required<BackoffOptions>;
  private readonly random: () => number;

  constructor(options: BackoffOptions, random: () => number = Math.random) {
    this.options = { factor: 2, jitter: 0.2, ...options };
    this.random = random;
  }

  get attempts() { return this.attempt; }

  next() {
    const { initialMs, maxMs, factor, jitter } = this.options;
    const base = Math.min(maxMs, initialMs * factor ** this.attempt++);
    return Math.round(base * (1 + jitter * this.random()));
  }

  reset() { this.attempt = 0; }
}
