import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fixture, testIdentity, type Device } from "../server";
import { roleIds } from "../../src/database";

type Info = { setupRequired: boolean; ownerRecovery?: boolean; passwordRequired: boolean };

async function withDirectory(run: (directory: string) => Promise<void>) {
  const root = await mkdtemp(join(tmpdir(), "voice-host-"));
  try { await run(join(root, "data")); }
  finally { await rm(root, { recursive: true, force: true }); }
}

/** Runs `admin setup-token --yes` against a stopped server's directory and returns the printed token. */
async function issueSetupToken(server: Awaited<ReturnType<typeof fixture>>) {
  const issue = Bun.spawn([...server.command, "admin", "setup-token", "--yes"], { env: server.defaultEnv, stdout: "pipe", stderr: "pipe" });
  const output = await new Response(issue.stdout).text();
  expect(await issue.exited).toBe(0);
  const token = output.match(/^ {2}([A-Za-z0-9_-]{43})$/m)?.[1];
  expect(token).toBeDefined();
  return token!;
}

test("the CLI issues a setup token that restores Owner access once an Owner exists", () => withDirectory(async (directory) => {
  const first = await fixture({ directory });
  const member = testIdentity();
  const lost = testIdentity();
  let previousOwner: Device;
  try {
    previousOwner = await first.owner(lost);
    await first.register("Member", member);
  } finally { await first.stop(); }

  const token = await issueSetupToken(first);
  const server = await fixture({ directory, port: first.port });
  try {
    expect(server.setupToken).toBe("");
    expect((await server.call<Info>("/api/v1/server/info")).payload).toMatchObject({ setupRequired: false, ownerRecovery: true });
    const bootstrap = async (value: string) => ({
      displayName: "Member", deviceName: "Recovery", token: value, identity: await server.proof("bootstrap", member, "Recovery"),
    });
    expect((await server.fail("/api/v1/admin/bootstrap", await bootstrap("x".repeat(43)))).status).toBe(401);
    const restored = await server.call<Device>("/api/v1/admin/bootstrap", await bootstrap(token));
    expect(restored.response.status).toBe(201);
    expect(restored.payload.account.roles).toContain(roleIds.Owner);
    expect((await server.fail("/api/v1/admin/bootstrap", await bootstrap(token))).status).toBe(404);
    expect((await server.call<Info>("/api/v1/server/info")).payload.ownerRecovery).toBeUndefined();

    // The previous Owner's device is treated as lost: its sessions end and its account is no longer an Owner.
    expect((await server.fail("/api/v1/account", undefined, previousOwner!.accessToken)).status).toBe(401);
    const signedIn = await server.call<Device>("/api/v1/auth/identity/login", await server.proof("login", lost));
    expect(signedIn.response.status).toBe(200);
    expect(signedIn.payload.account.roles).not.toContain(roleIds.Owner);
  } finally { await server.stop(); }
}));

test("owner recovery creates an Owner for a new identity, needs the shared password, and expires", () => withDirectory(async (directory) => {
  const environment = { VOICE_SERVER_PASSWORD: "shared phrase" };
  const first = await fixture({ directory, environment });
  try {
    expect((await first.call("/api/v1/admin/bootstrap", {
      displayName: "Owner", deviceName: "Test", token: first.setupToken, identity: await first.proof("bootstrap", testIdentity()),
      password: "shared phrase",
    })).response.status).toBe(201);
  } finally { await first.stop(); }

  const replacement = testIdentity();
  let token = await issueSetupToken(first);
  let server = await fixture({ directory, port: first.port, environment });
  try {
    const bootstrap = async (value: string, password?: string) => ({
      displayName: "Replacement", deviceName: "Recovery", token: value, password,
      identity: await server.proof("bootstrap", replacement, "Recovery"),
    });
    expect((await server.fail("/api/v1/admin/bootstrap", await bootstrap(token))).status).toBe(401);
    const restored = await server.call<Device>("/api/v1/admin/bootstrap", await bootstrap(token, "shared phrase"));
    expect(restored.response.status).toBe(201);
    expect(restored.payload.account.displayName).toBe("Replacement");
    expect(restored.payload.account.roles).toContain(roleIds.Owner);
  } finally { await server.stop(); }

  token = await issueSetupToken(first);
  const sqlite = new Database(join(directory, "server.db"));
  try { sqlite.run("UPDATE setup SET expires_at = ?", [Date.now() - 1000]); }
  finally { sqlite.close(); }
  server = await fixture({ directory, port: first.port, environment });
  try {
    expect((await server.call<Info>("/api/v1/server/info")).payload.ownerRecovery).toBeUndefined();
    expect((await server.fail("/api/v1/admin/bootstrap", {
      displayName: "Late", deviceName: "Recovery", token, password: "shared phrase",
      identity: await server.proof("bootstrap", testIdentity(), "Recovery"),
    })).status).toBe(404);
  } finally { await server.stop(); }
}));

test("server.password in the TOML is applied whenever it changes, including to empty", () => withDirectory(async (directory) => {
  const file = join(directory, "server.toml");
  const writePassword = (password: string) => Bun.write(file, `[server]\npassword = ${JSON.stringify(password)}\n`);
  const start = () => fixture({ directory, cleanup: false });
  const register = async (server: Awaited<ReturnType<typeof start>>, password?: string) =>
    (await server.call("/api/v1/auth/register", {
      displayName: "Listener", deviceName: "Test", identity: await server.proof("register", testIdentity()), password,
    })).response.status;

  await writePassword("first phrase");
  let server = await start();
  try {
    expect((await server.call<Info>("/api/v1/server/info")).payload.passwordRequired).toBe(true);
    expect(await register(server)).toBe(401);
    expect(await register(server, "first phrase")).toBe(201);
  } finally { await server.stop(); }

  await writePassword("second phrase");
  server = await start();
  try {
    expect(await register(server, "first phrase")).toBe(401);
    expect(await register(server, "second phrase")).toBe(201);
  } finally { await server.stop(); }

  await writePassword("");
  server = await start();
  try {
    expect((await server.call<Info>("/api/v1/server/info")).payload.passwordRequired).toBe(false);
    expect(await register(server)).toBe(201);
  } finally { await server.stop(); }
}));

test("a password saved in the app is kept while the TOML password is unchanged", () => withDirectory(async (directory) => {
  let server = await fixture({ directory, cleanup: false });
  try {
    const owner = await server.owner();
    const saved = await server.call("/api/v1/admin/password", { password: "app phrase" }, owner.accessToken, "PATCH");
    expect(saved.response.status).toBe(200);
  } finally { await server.stop(); }
  server = await fixture({ directory, cleanup: false });
  try {
    expect((await server.call<Info>("/api/v1/server/info")).payload.passwordRequired).toBe(true);
  } finally { await server.stop(); }
}));
