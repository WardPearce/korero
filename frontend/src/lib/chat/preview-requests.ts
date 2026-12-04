type OriginQueue = { active: number; waiting: (() => void)[] };

/** Keeps requests from this client within the server's per-account concurrency limit. */
export class PreviewRequests {
  private readonly origins = new Map<string, OriginQueue>();

  constructor(private readonly limit: number) {}

  async run<T>(origin: string, work: () => Promise<T>) {
    let queue = this.origins.get(origin);
    if (!queue) {
      queue = { active: 0, waiting: [] };
      this.origins.set(origin, queue);
    }
    if (queue.active < this.limit) queue.active++;
    else await new Promise<void>((admit) => queue.waiting.push(admit));

    try {
      return await work();
    } finally {
      const next = queue.waiting.shift();
      if (next) next();
      else if (--queue.active === 0) this.origins.delete(origin);
    }
  }
}
