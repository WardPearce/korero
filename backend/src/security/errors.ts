export const errors = {
  INVALID_REQUEST: [400, "Invalid request"],
  VERSION_UNSUPPORTED: [400, "Unsupported protocol version"],
  AUTH_FAILED: [401, "Authentication failed"],
  FORBIDDEN: [403, "Operation not permitted"],
  NOT_FOUND: [404, "Resource not found"],
  CONFLICT: [409, "Resource state conflicts with the request"],
  E2EE_UNSUPPORTED: [415, "This channel uses end-to-end encrypted voice, which this client does not support"],
  CODEC_UNSUPPORTED: [415, "The media uses a codec this client cannot decode"],
  REFRESH_RETRY: [409, "Refresh already advanced; use the newest credentials"],
  LIMIT: [429, "Resource limit reached"],
  RATE_LIMITED: [429, "Too many requests"],
  UNAVAILABLE: [503, "Service unavailable"],
  INTERNAL: [500, "Internal server error"],
} as const;
export type ErrorCode = keyof typeof errors;
export class ProtocolError extends Error {
  constructor(readonly code: ErrorCode, message: string = errors[code][1]) { super(message); }
}
export function fail(code: ErrorCode): never { throw new ProtocolError(code); }
export function errorResponse(error: unknown) {
  const code = error instanceof ProtocolError ? error.code : "INTERNAL";
  return { status: errors[code][0], error: { code, message: error instanceof ProtocolError ? error.message : errors[code][1] } };
}

export class RateLimit {
  private readonly buckets = new Map<string, { available: number; updated: number }>();
  constructor(private readonly capacity: number, private readonly maxBuckets = 8192) {}
  take(key: string, cost = 1) {
    const now = performance.now();
    let bucket = this.buckets.get(key);
    if (!bucket) {
      // Buckets are kept in least-recently-used order. Evicting the oldest bounds memory
      // without letting a flood of new keys lock out every other client.
      while (this.buckets.size >= this.maxBuckets) this.buckets.delete(this.buckets.keys().next().value!);
      bucket = { available: this.capacity, updated: now };
    }
    bucket.available = Math.min(this.capacity, bucket.available + (now - bucket.updated) * this.capacity / 60000);
    bucket.updated = now;
    this.buckets.delete(key);
    this.buckets.set(key, bucket);
    if (bucket.available < cost) fail("RATE_LIMITED");
    bucket.available -= cost;
  }

  /** Milliseconds until `take(key, cost)` would succeed. */
  retryAfterMs(key: string, cost = 1) {
    const bucket = this.buckets.get(key);
    if (!bucket) return 0;
    const available = Math.min(this.capacity, bucket.available + (performance.now() - bucket.updated) * this.capacity / 60000);
    return Math.max(0, Math.ceil((cost - available) * 60000 / this.capacity));
  }
}

/** Counts work in progress per key and refuses more than `limit` at once with `RATE_LIMITED`. */
export class InFlight {
  private readonly running = new Map<string, number>();

  constructor(private readonly limit: number) {}

  async run<T>(key: string, work: () => Promise<T>) {
    const active = this.running.get(key) ?? 0;
    if (active >= this.limit) fail("RATE_LIMITED");
    this.running.set(key, active + 1);
    try { return await work(); } finally {
      const remaining = this.running.get(key)! - 1;
      if (remaining) this.running.set(key, remaining);
      else this.running.delete(key);
    }
  }
}
