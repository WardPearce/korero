import { expect, test } from "bun:test";
import type { Config } from "../../src/config";
import { MessageSearch } from "../../src/modules/message-search";
import type { SearchJob } from "../../src/modules/message-search-worker";

const config = { directory: "/nonexistent", limits: { message_searches_per_minute: 60, message_searches_global_per_minute: 600 } } as unknown as Config;
const query = { channelId: crypto.randomUUID(), term: "hello", cutoff: 0 };

/** Answers jobs in order, but stops answering anything once it receives the slow account's job, as a busy worker would. */
function fakeWorker(slowAccount: string, created: string[][]) {
  const received: string[] = [];
  created.push(received);
  let stuck = false;
  const worker = {
    onmessage: undefined as undefined | ((event: { data: unknown }) => void),
    postMessage(job: SearchJob) {
      received.push(job.accountId);
      if (job.accountId === slowAccount) stuck = true;
      if (stuck) return;
      setTimeout(() => worker.onmessage?.({ data: { accountId: job.accountId, page: { messages: [], next: null } } }), 5);
    },
    terminate() {},
    addEventListener() {},
  };
  return worker as unknown as Worker;
}

test("a search that times out fails alone and the searches queued behind it still finish", async () => {
  const workers: string[][] = [];
  const search = new MessageSearch(config, { createWorker: () => fakeWorker("slow", workers), timeoutMs: 50 });
  try {
    const slow = search.run("slow", query);
    const queued = search.run("queued", query);
    const later = search.run("later", query);
    const page = { messages: [], next: null };
    await expect(Promise.allSettled([slow, queued, later])).resolves.toEqual([
      { status: "rejected", reason: expect.objectContaining({ code: "UNAVAILABLE" }) },
      { status: "fulfilled", value: page },
      { status: "fulfilled", value: page },
    ]);
    expect(workers).toEqual([["slow"], ["queued", "later"]]);
  } finally {
    search.close();
  }
});
