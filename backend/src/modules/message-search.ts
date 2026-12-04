import { join } from "node:path";
import { existsSync } from "node:fs";
import type { Config } from "../config";
import { fail, ProtocolError, RateLimit } from "../security/errors";
import type { SearchJob, SearchPage, SearchQuery, SearchResult } from "./message-search-worker";

type Pending = { job: SearchJob; resolve: (page: SearchPage) => void; reject: (error: ProtocolError) => void };
const embeddedWorker = "/$bunfs/root/modules/message-search-worker.js";
const timeoutMs = 5000;

export class MessageSearch {
  private readonly databasePath: string;
  private readonly perAccount: RateLimit;
  private readonly global: RateLimit;
  private readonly pending = new Map<string, Pending>();
  private worker?: Worker;
  private active?: { accountId: string; timeout: ReturnType<typeof setTimeout> };

  /** `createWorker` and `timeoutMs` exist for tests. */
  constructor(config: Config, private readonly options: { createWorker?: () => Worker; timeoutMs?: number } = {}) {
    this.databasePath = join(config.directory, "server.db");
    this.perAccount = new RateLimit(config.limits.message_searches_per_minute);
    this.global = new RateLimit(config.limits.message_searches_global_per_minute, 1);
  }

  async run(accountId: string, query: SearchQuery) {
    if (this.pending.has(accountId) || this.pending.size >= 8) fail("RATE_LIMITED");
    this.perAccount.take(accountId);
    this.global.take("search");
    const job: SearchJob = { ...query, accountId, databasePath: this.databasePath };
    return new Promise<SearchPage>((resolve, reject) => {
      this.pending.set(accountId, { job, resolve, reject });
      this.dispatch();
    });
  }

  /** The worker runs one query at a time. Start each timeout when that query leaves the queue. */
  private dispatch() {
    if (this.active) return;
    const next = this.pending.values().next().value;
    if (!next) return;
    const { job } = next;
    try {
      const worker = this.worker ?? this.startWorker();
      const timeout = setTimeout(() => {
        this.active = undefined;
        this.pending.delete(job.accountId);
        next.reject(new ProtocolError("UNAVAILABLE"));
        this.worker = undefined;
        worker.terminate();
        this.dispatch();
      }, this.options.timeoutMs ?? timeoutMs);
      this.active = { accountId: job.accountId, timeout };
      worker.postMessage(job);
    } catch {
      this.close();
    }
  }

  private startWorker() {
    let worker: Worker;
    try { worker = this.options.createWorker?.() ?? new Worker(existsSync(embeddedWorker) ? embeddedWorker : new URL("./message-search-worker.ts", import.meta.url).href); }
    catch { fail("UNAVAILABLE"); }
    this.worker = worker;
    worker.onmessage = ({ data }: MessageEvent<SearchResult>) => {
      if (this.worker !== worker || this.active?.accountId !== data.accountId) return;
      const pending = this.pending.get(data.accountId);
      if (!pending) return;
      clearTimeout(this.active.timeout);
      this.active = undefined;
      this.pending.delete(data.accountId);
      if (data.page) pending.resolve(data.page);
      else pending.reject(new ProtocolError("UNAVAILABLE"));
      this.dispatch();
    };
    const stopped = () => { if (this.worker === worker) this.close(); };
    worker.addEventListener("error", stopped);
    worker.addEventListener("close", stopped);
    return worker;
  }

  close() {
    const worker = this.worker;
    this.worker = undefined;
    if (this.active) clearTimeout(this.active.timeout);
    this.active = undefined;
    worker?.terminate();
    for (const { reject } of this.pending.values()) reject(new ProtocolError("UNAVAILABLE"));
    this.pending.clear();
  }
}
