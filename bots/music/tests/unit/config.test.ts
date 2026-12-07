import assert from "node:assert/strict";
import { chmod, mkdtemp, readFile, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, describe, it } from "node:test";
import { generateIdentity } from "korero-chat";
import { loadIdentity } from "../../src/bot/identity.ts";
import { normalizeFingerprint } from "../../src/bot/transport.ts";
import { ConfigError, loadConfig } from "../../src/config.ts";
import { Backoff, RateLimiter, Semaphore } from "../../src/utils/limits.ts";
import { createLogger, redactText, silentLogger } from "../../src/utils/logger.ts";

const base = { KORERO_SERVER_URL: "chat.example.org" };

describe("loadConfig", () => {
  it("applies defaults", () => {
    const config = loadConfig(base);
    assert.equal(config.korero.origin, "https://chat.example.org:8443");
    assert.equal(config.commands.prefix, "!");
    assert.equal(config.commands.allowEveryone, false);
    assert.equal(config.commands.allowedAccountIds.size, 0);
    assert.equal(config.playback.maxQueueSize, 50);
    assert.equal(config.playback.maxTrackDurationSeconds, 7200);
    assert.equal(config.playback.defaultVolume, 50);
    assert.equal(config.tools.ytDlp, "yt-dlp");
    assert.deepEqual(config.channel, { preferred: undefined, password: undefined }, "no channel: join the first accessible one");
    assert.equal(config.playback.idleDisconnectSeconds, 0, "stays in its channel by default");
  });

  it("requires the server and validates an optional preferred channel", () => {
    assert.throws(() => loadConfig({ ...base, KORERO_SERVER_URL: "" }), /KORERO_SERVER_URL is required/);
    assert.throws(() => loadConfig({ ...base, KORERO_SERVER_URL: "http://chat.example.org" }), ConfigError);
    assert.throws(() => loadConfig({ ...base, KORERO_CHANNEL_ID: "lobby" }), /must be a channel UUID/);
    assert.deepEqual(loadConfig({ ...base, KORERO_CHANNEL_ID: "00000000-0000-4000-8000-0000000000AA", KORERO_CHANNEL_PASSWORD: "pw" }).channel,
      { preferred: "00000000-0000-4000-8000-0000000000aa", password: "pw" });
  });

  it("rejects the old separate command and voice channel settings", () => {
    for (const name of ["KORERO_COMMAND_CHANNEL_ID", "KORERO_VOICE_CHANNEL_ID", "KORERO_VOICE_CHANNEL_PASSWORD"]) {
      assert.throws(() => loadConfig({ ...base, [name]: "00000000-0000-4000-8000-000000000001" }), /no longer used/);
    }
  });

  it("validates numbers, booleans, the prefix and the allow-list", () => {
    assert.throws(() => loadConfig({ ...base, DEFAULT_VOLUME: "101" }), /between 0 and 100/);
    assert.throws(() => loadConfig({ ...base, MAX_QUEUE_SIZE: "ten" }), /whole number/);
    assert.throws(() => loadConfig({ ...base, BOT_ALLOW_EVERYONE: "maybe" }), /true or false/);
    assert.throws(() => loadConfig({ ...base, BOT_PREFIX: "a b" }), /BOT_PREFIX/);
    assert.throws(() => loadConfig({ ...base, BOT_ALLOWED_ACCOUNT_IDS: "admin" }), /invalid account ID/);
    const config = loadConfig({ ...base, BOT_ALLOWED_ACCOUNT_IDS: " 00000000-0000-4000-8000-00000000000A, 00000000-0000-4000-8000-00000000000b ",
      BOT_ALLOW_EVERYONE: "yes" });
    assert.deepEqual([...config.commands.allowedAccountIds], ["00000000-0000-4000-8000-00000000000a", "00000000-0000-4000-8000-00000000000b"]);
    assert.equal(config.commands.allowEveryone, true);
  });

  it("reads secrets from *_FILE variables, but not both forms", () => {
    const files: Record<string, string> = { "/run/secrets/password": "hunter2\n" };
    const read = (path: string) => files[path] ?? "";
    assert.equal(loadConfig({ ...base, KORERO_SERVER_PASSWORD_FILE: "/run/secrets/password" }, read).korero.serverPassword, "hunter2");
    assert.throws(() => loadConfig({ ...base, KORERO_SERVER_PASSWORD: "a", KORERO_SERVER_PASSWORD_FILE: "/x" }, read), /only one/);
  });

  it("normalises the TLS pin", () => {
    const pin = "sha256/" + "A".repeat(43) + "=";
    assert.equal(loadConfig({ ...base, KORERO_TLS_FINGERPRINT: "A".repeat(43) + "=" }).korero.tlsFingerprint, pin);
    assert.throws(() => normalizeFingerprint("sha256/short"), /sha256/);
  });
});

describe("identity storage", () => {
  const directories: string[] = [];
  after(() => Promise.all(directories.map((path) => rm(path, { recursive: true, force: true }))));
  const temporary = async () => { const path = await mkdtemp(join(tmpdir(), "kmb-identity-")); directories.push(path); return path; };

  it("generates a key once, owner-only, and reuses it", async () => {
    const directory = join(await temporary(), "data");
    const first = await loadIdentity(directory, undefined, silentLogger);
    const file = join(directory, "identity.json");
    assert.equal((await stat(file)).mode & 0o777, 0o600);
    assert.equal((await stat(directory)).mode & 0o777, 0o700);
    const second = await loadIdentity(directory, undefined, silentLogger);
    assert.equal(second.identity.privateKey, first.identity.privateKey);
    await second.remember("acct", "https://x:8443");
    assert.equal(JSON.parse(await readFile(file, "utf8")).accountId, "acct");
    assert.equal((await stat(file)).mode & 0o777, 0o600);
  });

  it("refuses an identity file other users can read", async () => {
    const directory = await temporary();
    await writeFile(join(directory, "identity.json"), JSON.stringify({ version: 1, privateKey: (await generateIdentity()).privateKey }));
    await chmod(join(directory, "identity.json"), 0o644);
    await assert.rejects(loadIdentity(directory, undefined, silentLogger), /chmod 600/);
  });

  it("prefers a key from the environment and writes nothing", async () => {
    const directory = join(await temporary(), "unused");
    const { privateKey, publicKey } = await generateIdentity();
    const record = await loadIdentity(directory, privateKey, silentLogger);
    assert.equal(record.identity.publicKey, publicKey);
    await assert.rejects(stat(directory));
  });

  it("rejects a malformed key", async () => {
    await assert.rejects(loadIdentity(await temporary(), "not-a-key", silentLogger));
  });
});

describe("logging", () => {
  it("redacts secrets by key and signed URLs in text", () => {
    const lines: string[] = [];
    const logger = createLogger({ write: (line) => lines.push(line), json: true });
    logger.info("Fetching https://rr1.googlevideo.com/videoplayback?sig=abc", {
      password: "hunter2", privateKey: "k", headers: { Cookie: "c" }, nested: { accessToken: "t" }, url: "https://x/?token=zzz&a=1",
    });
    const entry = JSON.parse(lines[0]!);
    assert.equal(entry.password, "[redacted]");
    assert.equal(entry.privateKey, "[redacted]");
    assert.equal(entry.headers, "[redacted]");
    assert.equal(entry.nested.accessToken, "[redacted]");
    assert.equal(entry.url, "https://x/?token=[redacted]&a=1");
    assert.doesNotMatch(lines[0]!, /hunter2|sig=abc|googlevideo/);
  });

  it("filters by level", () => {
    const lines: string[] = [];
    const logger = createLogger({ level: "warn", write: (line) => lines.push(line) });
    logger.info("hidden");
    logger.warn("shown");
    assert.equal(lines.length, 1);
    assert.equal(redactText("Bearer abc.def"), "[redacted]");
  });
});

describe("limits", () => {
  it("caps concurrency and the waiting line", async () => {
    const semaphore = new Semaphore(1, 1);
    let release!: () => void;
    const first = semaphore.use(() => new Promise<void>((done) => { release = done; }));
    const second = semaphore.use(async () => "second");
    await assert.rejects(semaphore.use(async () => "third"), /Too many requests/);
    release();
    await first;
    assert.equal(await second, "second");
    assert.equal(semaphore.running, 0);
  });

  it("rate-limits per key over a sliding window", () => {
    let now = 0;
    const limiter = new RateLimiter(2, 1000, () => now);
    assert.equal(limiter.take("a"), 0);
    assert.equal(limiter.take("a"), 0);
    assert.equal(limiter.take("a"), 1000);
    assert.equal(limiter.take("b"), 0);
    now = 1001;
    assert.equal(limiter.take("a"), 0);
  });

  it("backs off exponentially up to a ceiling", () => {
    const backoff = new Backoff({ initialMs: 100, maxMs: 1000, jitter: 0 });
    assert.deepEqual([1, 2, 3, 4, 5].map(() => backoff.next()), [100, 200, 400, 800, 1000]);
    backoff.reset();
    assert.equal(backoff.next(), 100);
  });
});
