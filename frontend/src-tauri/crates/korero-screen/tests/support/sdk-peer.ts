// Bridges the native pipeline tests to real SDK sessions on the Bun mediasoup fixture.
import { createInterface } from "node:readline";
import { fixture } from "../../../../../../backend/tests/server";
import { generateIdentity } from "../../../../../../sdk/src/identity";
import { KoreroClient } from "../../../../../../sdk/src/session";
import type { Transport } from "../../../../../../sdk/src/transport";
import type { Snapshot } from "../../../../../../sdk/src/types";

const backend = await fixture({ host: "127.0.0.1" });
const transport: Transport = {
  fetch: (input, { timeout, ...init }) => fetch(input, { ...init, tls: backend.tls,
    redirect: "error", signal: AbortSignal.timeout(timeout) }),
  openSocket: (url) => new WebSocket(url, { tls: backend.tls }) as ReturnType<Transport["openSocket"]>,
};
const sessions = new Map<string, { sdk: KoreroClient; snapshot: Snapshot | null }>();

async function open(peer: string) {
  const sdk = new KoreroClient(backend.origin, { transport });
  const session = { sdk, snapshot: null as Snapshot | null };
  sessions.set(peer, session);
  sdk.on("state", ({ snapshot }) => { session.snapshot = snapshot; });
  return sdk.connect({
    deviceName: "GStreamer integration test",
    identity: await generateIdentity(),
    action: peer === "publisher"
      ? { operation: "bootstrap", displayName: "Screen sharing owner", token: backend.setupToken }
      : { operation: "register", displayName: "Screen viewer" },
  });
}

async function handle({ peer, method, args }: { peer: string; method: string; args: Record<string, unknown> }) {
  if (method === "connect") return open(peer);
  const session = sessions.get(peer);
  if (!session) throw new Error("Unknown SDK test session");
  switch (method) {
    case "snapshot": return session.snapshot;
    case "join": await session.sdk.channel(String(args.channelId)).join(); return null;
    case "signal": return await session.sdk.screenRequest(String(args.connectionId), String(args.channelId),
      String(args.kind), args.payload) ?? null;
    default: throw new Error("Unknown SDK test action");
  }
}

try {
  process.stdout.write(JSON.stringify({ value: null }) + "\n");
  for await (const line of createInterface({ input: process.stdin })) {
    try {
      const value = await handle(JSON.parse(line));
      process.stdout.write(JSON.stringify({ value }) + "\n");
    } catch (error) {
      process.stdout.write(JSON.stringify({ error: error instanceof Error ? error.message : String(error) }) + "\n");
    }
  }
} finally {
  await Promise.allSettled(Array.from(sessions.values(), ({ sdk }) => sdk.disconnect()));
  await backend.cleanup();
}
