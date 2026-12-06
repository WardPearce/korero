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

test("the CLI issues a setup token that restores Owner access once an Owner exists", () => withDirectory(async (directory) => {
  const first = await fixture({ directory });
  const member = testIdentity();
  try {
    await first.owner();
    await first.register("Member", member);
  } finally { await first.stop(); }

  const issue = Bun.spawn([...first.command, "admin", "setup-token", "--yes"], { env: first.defaultEnv, stdout: "pipe", stderr: "pipe" });
  const output = await new Response(issue.stdout).text();
  expect(await issue.exited).toBe(0);
  const token = output.match(/^ {2}([A-Za-z0-9_-]{43})$/m)?.[1];
  expect(token).toBeDefined();

  const server = await fixture({ directory, port: first.port });
  try {
    expect(server.setupToken).toBe("");
    expect((await server.call<Info>("/api/v1/server/info")).payload).toMatchObject({ setupRequired: false, ownerRecovery: true });
    const bootstrap = async (value: string) => ({
      displayName: "Member", deviceName: "Recovery", token: value, identity: await server.proof("bootstrap", member, "Recovery"),
    });
    expect((await server.fail("/api/v1/admin/bootstrap", await bootstrap("x".repeat(43)))).status).toBe(401);
    const restored = await server.call<Device>("/api/v1/admin/bootstrap", await bootstrap(token!));
    expect(restored.response.status).toBe(201);
    expect(restored.payload.account.roles).toContain(roleIds.Owner);
    expect((await server.fail("/api/v1/admin/bootstrap", await bootstrap(token!))).status).toBe(404);
    expect((await server.call<Info>("/api/v1/server/info")).payload.ownerRecovery).toBeUndefined();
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
