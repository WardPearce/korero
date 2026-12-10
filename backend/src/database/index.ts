import { Database } from "bun:sqlite";
import { join } from "node:path";
import { randomUUID } from "node:crypto";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { and, eq, inArray, lt, lte, sql } from "drizzle-orm";
import { integer, sqliteTable, text } from "drizzle-orm/sqlite-core";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import { readMigrationFiles } from "drizzle-orm/migrator";
import { existsSync } from "node:fs";
import * as schema from "./schema";

export const LOBBY = "00000000-0000-4000-8000-000000000001";
export const DEFAULT_ROLE_KEY = "defaultRole";
/** Built-in role names, in rank order. They seed new servers; afterwards each is a renamable label. */
export const roles = ["Guest", "Member", "Moderator", "Administrator", "Owner"] as const;
export type BuiltInRole = typeof roles[number];
/** Fixed IDs that identify the built-in roles whatever they are named. */
export const roleIds: Readonly<Record<BuiltInRole, string>> = {
  Guest: "00000000-0000-4000-8000-000000000100",
  Member: "00000000-0000-4000-8000-000000000101",
  Moderator: "00000000-0000-4000-8000-000000000102",
  Administrator: "00000000-0000-4000-8000-000000000103",
  Owner: "00000000-0000-4000-8000-000000000104",
};
/** Built-in role IDs in rank order: the index is the rank. */
export const builtInRoleIds: readonly string[] = roles.map((name) => roleIds[name]);
export const INITIAL_ROLE = roleIds.Member;
/** Built-in roles whose permissions can be edited. */
export const editableBuiltInRoleIds: readonly string[] = [roleIds.Guest, roleIds.Member, roleIds.Moderator];
/** A role ID. */
export type Role = string;
/** Every account holds at least one of these. */
export const baseRoleIds: readonly string[] = [roleIds.Guest, roleIds.Member];
export const MAX_ACCOUNT_ROLES = 25;
export function isBaseRole(role: Role) { return baseRoleIds.includes(role); }
/** Built-in roles rank by position. Custom roles (negative database ranks) share a tier between Moderator and Administrator. */
export function roleRank(id: Role, dbRank: number) {
  if (dbRank < 0) return 2.5;
  const rank = builtInRoleIds.indexOf(id);
  return rank < 0 ? dbRank : rank;
}
/** Highest rank first. Among custom roles the earliest created (database rank closest to zero) comes first. */
export function sortRoles(rows: readonly { id: Role; rank: number }[]) {
  return [...rows].sort((a, b) => roleRank(b.id, b.rank) - roleRank(a.id, a.rank) || b.rank - a.rank).map(({ id }) => id);
}
export const permissions = ["join", "speak", "text", "createChannels", "editChannels", "deleteChannels", "move", "mute", "kick",
  "ban", "manageRoles", "manageInvitations", "manageSettings", "viewAdmin", "attachFiles", "sendDirectMessages",
  "shareScreen", "useCamera", "whisper", "removeChannels", "pinMessages", "manageEmojis",
  "startActivities", "joinActivities", "spectateActivities", "manageActivities", "grantTalkPower", "bypassChannelPassword"] as const;
export type Permission = typeof permissions[number];
export const channelPermissions = ["join", "speak", "text", "deleteChannels", "mute",
  "attachFiles", "shareScreen", "useCamera", "whisper", "pinMessages",
  "startActivities", "joinActivities", "spectateActivities", "manageActivities", "grantTalkPower", "bypassChannelPassword"] as const;
export const inheritedChannelPermissions = [...channelPermissions, "createChannels", "editChannels", "removeChannels", "move"] as const;
export const memberPermissions = ["join", "speak", "text", "attachFiles", "sendDirectMessages", "shareScreen", "useCamera", "whisper",
  "startActivities", "joinActivities", "spectateActivities"] as const;
/** Built-in roles' starting talk power. Migration 0034 sets the same values on existing servers. */
export const defaultTalkPower: Record<typeof roles[number], number> = { Guest: 0, Member: 0, Moderator: 50, Administrator: 75, Owner: 100 };
export const MAX_TALK_POWER = 1000;
export const defaultPermissions: Record<typeof roles[number], readonly Permission[]> = {
  Guest: ["join"], Member: memberPermissions, Moderator: [...memberPermissions, "move", "mute", "kick", "manageInvitations", "pinMessages", "manageActivities",
    "grantTalkPower"],
  Administrator: permissions, Owner: permissions,
};

const sqliteCatalog = sqliteTable("sqlite_master", { type: text().notNull(), name: text().notNull() });
export const migrationHistory = sqliteTable("__drizzle_migrations", {
  hash: text().notNull(),
  createdAt: integer("created_at").notNull(),
});

export function lockDirectory(directory: string) {
  const client = new Database(join(directory, "instance.lock.sqlite"));
  const lock = drizzle(client);
  try {
    // Retain SQLite's exclusive file lock until the server or maintenance command exits.
    lock.run(sql`PRAGMA busy_timeout = 0`);
    lock.run(sql`BEGIN EXCLUSIVE`);
  } catch {
    client.close();
    throw new Error("The data directory is already in use by another server or CLI command");
  }
  return () => client.close();
}

export function openDatabase(directory: string) {
  const client = new Database(join(directory, "server.db"), { strict: true });
  try {
    const db = drizzle(client, { schema });
    db.run(sql`PRAGMA foreign_keys = ON`);
    db.run(sql`PRAGMA journal_mode = WAL`);
    db.run(sql`PRAGMA busy_timeout = 3000`);
    db.run(sql`PRAGMA secure_delete = ON`);
    requireMessageSearch(client);
    const embedded = "/$bunfs/root/migrations";
    const config = { migrationsFolder: existsSync(embedded) ? embedded : join(import.meta.dir, "migrations") };
    const expected = readMigrationFiles(config);
    if (db.select({ name: sqliteCatalog.name }).from(sqliteCatalog)
      .where(and(eq(sqliteCatalog.type, "table"), eq(sqliteCatalog.name, "__drizzle_migrations"))).get()) {
      const applied = db.select().from(migrationHistory).orderBy(migrationHistory.createdAt).all();
      if (applied.some((row, index) => expected[index]?.hash !== row.hash || expected[index]?.folderMillis !== row.createdAt)) {
        throw new Error("Database migration history differs from this server build");
      }
    }
    migrate(db, config);
    db.transaction((tx) => {
      if (!tx.select().from(schema.metadata).limit(1).get()) {
        tx.insert(schema.metadata).values({ key: "serverId", value: randomUUID() }).run();
        tx.insert(schema.channels).values({ id: LOBBY, name: "Lobby" }).run();
        tx.insert(schema.permissionsTable).values(permissions.map((name) => ({ name })))
          .onConflictDoNothing({ target: schema.permissionsTable.name }).run();
        tx.insert(schema.rolesTable).values(roles.map((name, rank) => ({ id: roleIds[name], name, rank,
          talkPower: defaultTalkPower[name] }))).run();
        tx.insert(schema.rolePermissions).values(roles.flatMap((role) =>
          defaultPermissions[role].map((permission) => ({ role: roleIds[role], permission })))).run();
      }
    }, { behavior: "immediate" });
    return db;
  } catch (error) { client.close(); throw error; }
}

/** Message search needs FTS5's trigram tokenizer and `secure-delete` option (SQLite 3.42+). Fail before migrating without them. */
function requireMessageSearch(client: Database) {
  try {
    client.run("CREATE VIRTUAL TABLE temp.message_search_probe USING fts5(text, tokenize='trigram')");
    client.run("INSERT INTO temp.message_search_probe (message_search_probe, rank) VALUES ('secure-delete', 1)");
    client.run("DROP TABLE temp.message_search_probe");
  } catch (error) {
    const { version } = client.query<{ version: string }, []>("SELECT sqlite_version() AS version").get()!;
    throw new Error(`Message search needs SQLite 3.42 or newer with FTS5 and its trigram tokenizer, but this runtime has SQLite ${version} `
      + `(${error instanceof Error ? error.message : error}). Upgrade Bun; on macOS, Bun uses the system SQLite library.`);
  }
}

/** Compares the message search index with the `messages` table. Throws if they differ. */
export function checkSearchIndex(db: Store) {
  db.run(sql`INSERT INTO message_search (message_search, rank) VALUES ('integrity-check', 1)`);
}

/** Rebuilds the message search index from the `messages` table. */
export function rebuildSearchIndex(db: Store) {
  db.run(sql`INSERT INTO message_search (message_search) VALUES ('rebuild')`);
}

export type Store = ReturnType<typeof openDatabase>;

export type Queries = Pick<Store, "select" | "insert" | "update" | "delete">;

export function snapshotDatabase(db: Store, destination: string) {
  // The ORM has no backup builder. SQLite snapshots committed WAL contents directly to disk.
  db.run(sql`VACUUM INTO ${destination}`);
}

export function audit(db: Queries, actorId: string | null, action: string, targetId: string | null,
  details?: NonNullable<typeof schema.auditEvents.$inferInsert.details>) {
  db.insert(schema.auditEvents).values({ actorId, action, targetId, details, createdAt: Date.now() }).run();
}

export function limitAuditInserts(db: Store, maxEvents: number) {
  // A TEMP trigger uses this server's configured limit and does not persist in backups.
  // Trim one row on each insert to keep up with writes between cleanup batches.
  db.run(sql`CREATE TEMP TRIGGER trim_audit_overflow AFTER INSERT ON main.audit BEGIN
    DELETE FROM audit WHERE id = NEW.id - ${sql.raw(Number(maxEvents).toString())};
  END`);
}

export function pruneAudit(db: Store, cutoff: number, maxEvents: number) {
  const { id, createdAt } = schema.auditEvents;
  const expired = db.select({ id }).from(schema.auditEvents).where(lt(createdAt, cutoff)).orderBy(createdAt).limit(1000);
  db.delete(schema.auditEvents).where(inArray(id, expired)).run();

  const overflow = db.select({ id }).from(schema.auditEvents)
    .where(lte(id, sql`(SELECT max(id) FROM audit) - ${maxEvents}`)).orderBy(id).limit(1000);
  db.delete(schema.auditEvents).where(inArray(id, overflow)).run();
}
