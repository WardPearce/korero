import { expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import { cp, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { roleIds } from "../../../src/database";

const migrations = join(import.meta.dir, "../../../src/database/migrations");

test("upgrading grants activity permissions by existing voice and moderation grants", async () => {
  const root = await mkdtemp(join(tmpdir(), "activity-migration-"));
  try {
    // Migrate to the release before activities existed.
    const before = join(root, "before");
    await cp(migrations, before, { recursive: true });
    const journalPath = join(before, "meta/_journal.json");
    const journal = JSON.parse(await readFile(journalPath, "utf8")) as { entries: { tag: string }[] };
    // Drop this migration and every later one: drizzle skips migrations older than the last applied.
    journal.entries = journal.entries.slice(0, journal.entries.findIndex(({ tag }) => tag === "0032_activity_permissions"));
    await writeFile(journalPath, JSON.stringify(journal));
    const client = new Database(join(root, "server.db"));
    const db = drizzle(client);
    migrate(db, { migrationsFolder: before });

    const old = ["join", "speak", "text", "mute", "kick", "move", "attachFiles", "sendDirectMessages", "shareScreen", "useCamera", "whisper"];
    for (const name of old) client.run("INSERT OR IGNORE INTO permissions (name) VALUES (?)", [name]);
    const talkers = crypto.randomUUID();
    const listeners = crypto.randomUUID();
    const roles: [string, string, number, string[]][] = [
      [roleIds.Guest, "Guest", 0, ["join"]],
      [roleIds.Member, "Member", 1, ["join", "speak", "text"]],
      [roleIds.Moderator, "Moderator", 2, ["join", "speak", "text", "mute", "kick", "move"]],
      [talkers, "Talkers", -1, ["join", "speak"]],
      [listeners, "Listeners", -2, ["join"]],
    ];
    for (const [id, name, rank, grants] of roles) {
      client.run("INSERT INTO roles (id, name, rank) VALUES (?, ?, ?)", [id, name, rank]);
      for (const permission of grants) client.run("INSERT INTO role_permissions (role, permission) VALUES (?, ?)", [id, permission]);
    }

    migrate(db, { migrationsFolder: migrations });
    const grantsOf = (role: string) => client.query<{ permission: string }, [string]>("SELECT permission FROM role_permissions WHERE role = ?")
      .all(role).map(({ permission }) => permission);
    const activity = ["startActivities", "joinActivities", "spectateActivities"];
    for (const role of [roleIds.Member, roleIds.Moderator, talkers]) expect(grantsOf(role)).toEqual(expect.arrayContaining(activity));
    for (const role of [roleIds.Guest, listeners]) expect(grantsOf(role).some((permission) => permission.endsWith("Activities"))).toBe(false);
    expect(grantsOf(roleIds.Moderator)).toContain("manageActivities");
    expect(grantsOf(roleIds.Member)).not.toContain("manageActivities");
    client.close();
  } finally { await rm(root, { recursive: true, force: true }); }
});
