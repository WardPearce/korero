import { spawn, type ChildProcess } from "node:child_process";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { X509Certificate } from "node:crypto";
import { certificateFingerprint } from "../../src/bot/transport.ts";

/** A throwaway Korero server started from this repository's backend, for live media tests. */
export interface LocalServer {
  origin: string;
  fingerprint: string;
  setupToken: string;
  /** Stops and starts the server on the same ports and data, dropping every connection. */
  restart(): Promise<void>;
  stop(): Promise<void>;
}

async function freePort() {
  return new Promise<number>((done, fail) => {
    const server = createServer();
    server.once("error", fail);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      server.close(() => typeof address === "object" && address ? done(address.port) : fail(new Error("No port")));
    });
  });
}

const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));

export async function startLocalServer(environment: Record<string, string> = {}): Promise<LocalServer> {
  const backend = resolve(import.meta.dirname, "../../../../backend");
  const directory = await mkdtemp(join(tmpdir(), "korero-music-live-"));
  const port = await freePort();
  let mediaPort = await freePort();
  while (mediaPort === port) mediaPort = await freePort();
  const origin = `https://127.0.0.1:${port}`;
  let output = "";
  const launch = () => {
    const started: ChildProcess = spawn(process.env.BUN_BIN ?? "bun", [join(backend, "src/index.ts")], {
      cwd: backend,
      stdio: ["ignore", "pipe", "inherit"],
      env: { ...process.env, VOICE_DATA_DIR: directory, VOICE_SERVER_HOST: "127.0.0.1", VOICE_SERVER_PORT: String(port),
        VOICE_MEDIA_PORT: String(mediaPort), VOICE_MEDIA_LISTEN_IPS: JSON.stringify(["127.0.0.1"]),
        VOICE_SERVER_ORIGINS: JSON.stringify([origin]), VOICE_LIMITS_AUTH_PER_MINUTE: "200",
        VOICE_LIMITS_REGISTRATION_PER_MINUTE: "100", ...environment },
    });
    started.stdout!.setEncoding("utf8").on("data", (chunk: string) => { output = (output + chunk).slice(-4096); });
    return started;
  };
  let child = launch();
  const halt = async () => {
    if (child.exitCode === null) {
      child.kill("SIGTERM");
      await Promise.race([new Promise((done) => child.once("exit", done)), sleep(4000)]);
      if (child.exitCode === null) child.kill("SIGKILL");
    }
  };
  const stop = async () => {
    await halt();
    await rm(directory, { recursive: true, force: true });
  };
  const restart = async () => {
    await halt();
    child = launch();
    const deadline = Date.now() + 20_000;
    while (Date.now() < deadline) {
      const ready = await fetch(`http://127.0.0.1:${port}/ready`).then(() => true, (error: { cause?: { code?: string } }) =>
        error.cause?.code !== "ECONNREFUSED");
      if (ready) return;
      await sleep(100);
    }
    throw new Error("The Korero server did not come back");
  };
  try {
    const deadline = Date.now() + 20_000;
    while (Date.now() < deadline) {
      if (child.exitCode !== null) throw new Error(`The Korero server exited with ${child.exitCode}`);
      const pem = await readFile(join(directory, "identity", "tls.pem"), "utf8").catch(() => "");
      const certificate = pem.match(/-----BEGIN CERTIFICATE-----[\s\S]+?-----END CERTIFICATE-----/)?.[0];
      const setupToken = output.match(/^(?:ADMIN SETUP TOKEN\r?\n  |First-owner setup token .*?: )([A-Za-z0-9_-]{43})\r?$/m)?.[1];
      if (certificate && setupToken) {
        const fingerprint = certificateFingerprint(new X509Certificate(certificate).raw);
        return { origin, fingerprint, setupToken, restart, stop };
      }
      await sleep(100);
    }
    throw new Error("Timed out waiting for the Korero server to start");
  } catch (error) {
    await stop();
    throw error;
  }
}
