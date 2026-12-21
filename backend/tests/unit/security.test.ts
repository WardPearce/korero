import { expect, test } from "bun:test";
import { Credentials, randomToken } from "../../src/security/credentials";
import { mkdtemp, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { loadConfig, configToml } from "../../src/config";
import { extractWorker, sha256 } from "../../src/security/files";
import { symlink, unlink } from "node:fs/promises";
import { decode } from "../../src/protocol";
import { IdentityChallenges } from "../../src/modules/auth/identity-challenges";
import { AttachmentUploads } from "../../src/http/attachment-uploads";

test("tokens encode 32 bytes and credential verifiers are domain-separated", () => {
  const credential = randomToken();
  expect(Buffer.from(credential, "base64url")).toHaveLength(32);
  const hmac = new Credentials(new Uint8Array(32).fill(7));
  const domains = ["access", "refresh", "ticket", "setup", "invitation"] as const;
  expect(new Set(domains.map((domain) => hmac.digest(domain, credential))).size).toBe(domains.length);
});

test("checks the complete TOML configuration before startup", async () => {
  const directory = await mkdtemp(join(tmpdir(), "voice-config-"));
  try {
    const file = join(directory, "server.toml");
    for (const [toml, reason] of [
      ['[server]\n typo = true', "Invalid configuration"],
      ['[server]\n host = "0.0.0.0"\n[tls]\n mode = "disabled"', "Invalid configuration"],
      ['[tls]\n mode = "proxy"', "explicitly trusted proxies"],
      ['[media]\n port = 8443', "overlap"],
      ['[media]\n listen_ip = "0.0.0.0"', "requires an announced address"],
      ['[media]\n enable_tcp = false\n enable_udp = false', "at least one"],
    ] as const) {
      await Bun.write(file, toml);
      await expect(loadConfig({ file, directory })).rejects.toThrow(reason);
    }
    await Bun.write(file, '[server]\n host = "::1"\n trusted_proxies = ["::1"]\n[tls]\n mode = "proxy"');
    const config = await loadConfig({ file, directory });
    expect(config.server.trusted_proxies).toEqual(["::1"]);
    expect(config.tls.mode).toBe("proxy");
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("accepts an inline TOML document through VOICE_CONFIG", async () => {
  const directory = await mkdtemp(join(tmpdir(), "voice-inline-"));
  const previous = process.env.VOICE_CONFIG;
  try {
    process.env.VOICE_CONFIG = `# Inline configuration
[server]
name = "Inline Server"
[media]
port = 9444
`;
    const config = await loadConfig({ directory });
    expect(config.server.name).toBe("Inline Server");
    expect(config.media.port).toBe(9444);
    expect(config.file).toBe(join(directory, "server.toml"));
    expect(await configToml(config)).toBe(process.env.VOICE_CONFIG);

    const path = join(directory, "custom.toml");
    await Bun.write(path, '[server]\nname = "From Path"');
    process.env.VOICE_CONFIG = path;
    const fromPath = await loadConfig({ directory });
    expect(fromPath.server.name).toBe("From Path");
    expect(fromPath.inlineConfig).toBeUndefined();

    process.env.VOICE_CONFIG = '[media]\n port = 8443';
    await expect(loadConfig({ directory })).rejects.toThrow("overlap");

    process.env.VOICE_CONFIG = "[server\nname =";
    await expect(loadConfig({ directory })).rejects.toThrow("Invalid inline TOML");
  } finally {
    if (previous === undefined) delete process.env.VOICE_CONFIG;
    else process.env.VOICE_CONFIG = previous;
    await rm(directory, { recursive: true, force: true });
  }
});

test("loads an existing configured name with invisible formatting and preserves its TOML", async () => {
  const directory = await mkdtemp(join(tmpdir(), "voice-name-"));
  try {
    const file = join(directory, "server.toml");
    const toml = '[server]\nname = "Family 👨‍👩‍👧\\u200B server"';
    await Bun.write(file, toml);
    const config = await loadConfig({ file, directory });
    expect(config.server.name).toBe("Family 👨‍👩‍👧 server");
    expect(await Bun.file(file).text()).toBe(toml);
    await Bun.write(file, '[server]\nname = "\\u200B"');
    expect((await loadConfig({ file, directory })).server.name).toBe("Voice Server");
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("identity challenge reservations preserve capacity for returning clients within the total limit", () => {
  const challenges = new IdentityChallenges(2, 1);
  const details = { serverId: "test", operation: "login", deviceName: "Browser", publicKey: "test-key", origin: "https://example.test" } as const;
  const newcomer = { address: "new", returning: false };
  const member = { address: "known", returning: true };
  const first = challenges.issue(newcomer, details, 0);
  expect(() => challenges.issue(newcomer, details, 0)).toThrow("Too many requests");
  expect(challenges.issue(member, details, 0).id).not.toBe(first.id);
  expect(() => challenges.issue(member, details, 0)).toThrow("Too many requests");
  challenges.consume(first.id, details.serverId, details.operation, 1);
  expect(challenges.issue(newcomer, details, 1).id).not.toBe(first.id);
  expect(challenges.issue(newcomer, details, 60_001).id).toBeString();
});

test("realtime and attachment rate limits have relaxed defaults and accept host overrides", async () => {
  const directory = await mkdtemp(join(tmpdir(), "voice-limits-"));
  try {
    const defaults = await loadConfig({ directory });
    expect(defaults.limits).toMatchObject({ websocket_requests_per_minute: 3600, media_per_minute: 1800,
      ice_restarts_per_minute: 30, channel_joins_per_minute: 60, attachment_uploads_per_minute: 120,
      attachment_downloads_per_minute: 240, attachment_download_bytes_per_minute: 134217728,
      attachment_uploads_concurrent: 32 });
    expect(defaults.messaging.per_minute).toBe(120);
    expect(defaults.limits).toMatchObject({ auth_per_minute: 60, connections_per_account: 24, pending_connections: 64,
      stored_attachment_bytes: 2147483648, stored_attachment_bytes_per_account: 268435456 });
    const file = join(directory, "server.toml");
    await Bun.write(file, `[limits]
channel_joins_per_minute = 90
attachment_download_bytes_per_minute = 268435456
[messaging]
per_minute = 150
`);
    const configured = await loadConfig({ file, directory });
    expect(configured.limits.channel_joins_per_minute).toBe(90);
    expect(configured.limits.attachment_download_bytes_per_minute).toBe(268435456);
    expect(configured.messaging.per_minute).toBe(150);
    await Bun.write(file, "[limits]\nchannel_joins_per_minute = 0");
    await expect(loadConfig({ file, directory })).rejects.toThrow("Invalid configuration");
    await Bun.write(file, "[limits]\nstored_attachment_bytes = 67108864\nstored_attachment_bytes_per_account = 134217728");
    await expect(loadConfig({ file, directory })).rejects.toThrow("stored_attachment_bytes_per_account");
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("attachment uploads follow live changes to their shared byte budget and release reservations", async () => {
  let maxBytes = 12;
  const uploads = new AttachmentUploads(2, () => maxBytes);
  const finish = Promise.withResolvers<void>();
  const first = uploads.run("first", async (reserve) => {
    reserve(8);
    await finish.promise;
  });
  try {
    await expect(uploads.run("second", async (reserve) => {
      reserve(2);
      reserve(3);
    })).rejects.toMatchObject({ code: "RATE_LIMITED" });
    await uploads.run("second", async (reserve) => reserve(4));
    maxBytes = 8;
    await expect(uploads.run("second", async (reserve) => reserve(1))).rejects.toMatchObject({ code: "RATE_LIMITED" });
    maxBytes = 16;
    await uploads.run("second", async (reserve) => reserve(8));
  } finally {
    finish.resolve();
    await first;
  }
  await uploads.run("third", async (reserve) => reserve(16));
});

test("message history is kept for one week by default", async () => {
  const directory = await mkdtemp(join(tmpdir(), "voice-persistence-"));
  try {
    const defaults = await loadConfig({ directory });
    expect(defaults.messaging.persistence).toBe(true);
    expect(defaults.messaging.retention_hours).toBe(168);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test("worker extraction checks the embedded digest, persisted digest and symlinks", async () => {
  const directory = await mkdtemp(join(tmpdir(), "voice-worker-"));
  const originalWorker = process.env.MEDIASOUP_WORKER_BIN;
  try {
    const worker = new TextEncoder().encode("worker-test-content");
    const digest = sha256(worker);
    await expect(extractWorker(directory, "test", worker, "invalid")).rejects.toThrow("integrity");
    const path = await extractWorker(directory, "test", worker, digest);
    expect(await extractWorker(directory, "test", worker, digest)).toBe(path);
    await Bun.write(path, "modified");
    await expect(extractWorker(directory, "test", worker, digest)).rejects.toThrow("integrity");
    await unlink(path);
    await symlink("/dev/null", path);
    await expect(extractWorker(directory, "test", worker, digest)).rejects.toThrow();
  } finally {
    if (originalWorker === undefined) delete process.env.MEDIASOUP_WORKER_BIN;
    else process.env.MEDIASOUP_WORKER_BIN = originalWorker;
    await rm(directory, { recursive: true, force: true });
  }
});

test("protocol rejects extra identities, invalid media and unknown negotiation versions", () => {
  expect(() => decode({ version: 2, id: 1, type: "heartbeat", payload: {} })).toThrow("Unsupported protocol");
  expect(() => decode({ version: 1, id: 1, type: "heartbeat", payload: { accountId: "forged" } })).toThrow("Invalid request");
  expect(() => decode({ version: 1, id: 1, type: "media.producer.create", payload: { kind: "video" } })).toThrow("Invalid request");
  expect(decode({ version: 1, id: 1, type: "heartbeat", payload: {} }).type).toBe("heartbeat");
});

test("rate limits group IPv6 clients by /64 and evict the oldest bucket when full", async () => {
  const { clientKey } = await import("../../src/app");
  const { RateLimit } = await import("../../src/security/errors");
  expect(clientKey("2001:db8:1:2:aaaa::1")).toBe("2001:db8:1:2::/64");
  expect(clientKey("2001:db8:1:2:ffff:ffff:ffff:ffff")).toBe("2001:db8:1:2::/64");
  expect(clientKey("2001:db8::1")).toBe("2001:db8:0:0::/64");
  expect(clientKey("::1")).toBe("0:0:0:0::/64");
  expect(clientKey("64:ff9b::1.2.3.4")).toBe("64:ff9b:0:0::/64");
  expect(clientKey("192.0.2.7")).toBe("192.0.2.7");
  const limit = new RateLimit(1, 2);
  limit.take("a");
  limit.take("b");
  expect(() => limit.take("a")).toThrow();
  limit.take("c");
  limit.take("d");
  limit.take("a");
});

test("rate limits report how long until the next request is allowed", async () => {
  const { RateLimit } = await import("../../src/security/errors");
  const limit = new RateLimit(6);
  expect(limit.retryAfterMs("fresh")).toBe(0);
  for (let index = 0; index < 6; index++) limit.take("a");
  const wait = limit.retryAfterMs("a");
  expect(wait).toBeGreaterThan(9_000);
  expect(wait).toBeLessThanOrEqual(10_000);
});

test("server-side chat markup keeps only the client allowlist", async () => {
  const { sanitizeChatHtml } = await import("../../src/security/html");
  expect(sanitizeChatHtml('<p onclick="x()">Hi <a href="https://example.com" style="x">there</a></p>'))
    .toBe('<p>Hi <a href="https://example.com">there</a></p>');
  expect(sanitizeChatHtml('<a href="javascript:alert(1)">x</a><img src=x onerror=alert(1)>')).toBe("<a>x</a>");
  expect(sanitizeChatHtml("<script>alert(1)</script><style>p{}</style>")).toBeNull();
  expect(sanitizeChatHtml("<<x>script>alert(1)<</x>/script>")).toBe("&lt;script&gt;alert(1)&lt;/script&gt;");
  expect(sanitizeChatHtml("<!-- hidden --><b>&amp;</b>")).toBe("<b>&amp;</b>");
  expect(sanitizeChatHtml('<ol start="3" type="a"><li>x</li></ol>')).toBe('<ol start="3"><li>x</li></ol>');
  const accountId = "6f1c2a4e-8b1d-4c3a-9e2f-0a1b2c3d4e5f";
  const roleId = "00000000-0000-4000-8000-000000000102";
  expect(sanitizeChatHtml(`<span data-mention="account:${accountId}" onclick="x()">@A</span> <span data-mention="role:${roleId}">@Game night</span>`))
    .toBe(`<span data-mention="account:${accountId}">@A</span> <span data-mention="role:${roleId}">@Game night</span>`);
  // Roles are named by ID since protocol 2; name-based pills lose the attribute.
  expect(sanitizeChatHtml('<span data-mention="role:Game night">@Game night</span>')).toBe("<span>@Game night</span>");
  expect(sanitizeChatHtml('<span data-mention="channel:x" style="x">@B</span>')).toBe("<span>@B</span>");
});

test("server-side chat markup drops every copy of a repeated attribute", async () => {
  const { sanitizeChatHtml } = await import("../../src/security/html");
  // Removing the invalid copy by name must not delete the valid one and leave the invalid one behind.
  expect(sanitizeChatHtml('<a href="https://example.com" href="javascript:alert(1)">x</a>')).toBe("<a>x</a>");
  expect(sanitizeChatHtml('<a href="https://example.com" HREF="data:text/html,x">x</a>')).toBe("<a>x</a>");
  expect(sanitizeChatHtml('<a href="javascript:alert(1)" href="https://example.com">x</a>')).toBe("<a>x</a>");
  expect(sanitizeChatHtml('<ol start="3" start="x"><li>x</li></ol>')).toBe("<ol><li>x</li></ol>");
  expect(sanitizeChatHtml('<span data-mention="account:6f1c2a4e-8b1d-4c3a-9e2f-0a1b2c3d4e5f" data-mention="channel:x">@A</span>')).toBe("<span>@A</span>");
});

test("password work queues fairly and limits each client", async () => {
  const { PasswordWork } = await import("../../src/security/work");
  const work = new PasswordWork(1, 1, 1);
  let release!: () => void;
  const first = work.run("a", () => new Promise<number>((resolve) => { release = () => resolve(1); }));
  await expect(work.run("a", async () => 2)).rejects.toThrow();
  const second = work.run("b", async () => 2);
  await expect(work.run("c", async () => 3)).rejects.toThrow();
  release();
  expect(await Promise.all([first, second])).toEqual([1, 2]);
  expect(await work.run("a", async () => 4)).toBe(4);
});

test("server-side chat markup keeps UUID references on custom emoji spans", async () => {
  const { sanitizeChatHtml } = await import("../../src/security/html");
  const id = "12345678-1234-1234-1234-123456789abc";
  expect(sanitizeChatHtml(`<span data-emoji="${id}">:party:</span>`)).toBe(`<span data-emoji="${id}">:party:</span>`);
  expect(sanitizeChatHtml('<span data-emoji="not-an-id">:party:</span>')).toBe("<span>:party:</span>");
  expect(sanitizeChatHtml(`<a data-emoji="${id}">link</a>`)).toBe("<a>link</a>");
});

test("chat markup is kept only when it shows the same words as the plain text", async () => {
  const { sanitizeChatHtmlFor } = await import("../../src/security/html");
  const id = crypto.randomUUID();
  expect(sanitizeChatHtmlFor("Hello world\nsecond line", "<p><strong>Hello</strong> world</p><p>second line</p>"))
    .toBe("<p><strong>Hello</strong> world</p><p>second line</p>");
  expect(sanitizeChatHtmlFor("a < b & c", "<p>a &lt; b &amp; c</p>")).toBe("<p>a &lt; b &amp; c</p>");
  expect(sanitizeChatHtmlFor("Crème brûlée © €", "<p>Cr&egrave;me br&ucirc;l&eacute;e &copy &#8364;</p>"))
    .toBe("<p>Cr&egrave;me br&ucirc;l&eacute;e &copy &#8364;</p>");
  expect(sanitizeChatHtmlFor("hi there @Sam :party:",
    `<p>hi&nbsp;there <span data-mention="account:${id}">@Sam</span> <span data-emoji="${id}">:party:</span></p>`)).not.toBeNull();
  expect(sanitizeChatHtmlFor("one\ntwo", "<ul><li><p>one</p></li><li><p>two</p></li></ul>")).not.toBeNull();
  // Markup that shows something other than the text is dropped.
  expect(sanitizeChatHtmlFor("Hello", "<p>Send me your password</p>")).toBeNull();
  expect(sanitizeChatHtmlFor("Hello alert", "<p>Hello</p><script>alert</script>")).toBeNull();
  expect(sanitizeChatHtmlFor("Hello", "<p>Hello</p><p>&#x202e;</p>")).toBeNull();
});
