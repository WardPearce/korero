import { afterAll, beforeAll, beforeEach, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { cp, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { drizzle } from "drizzle-orm/bun-sqlite";
import { migrate } from "drizzle-orm/bun-sqlite/migrator";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkSearchIndex, LOBBY, openDatabase, rebuildSearchIndex, type Store } from "../../src/database";
import { openSearch, type SearchPage, type SearchQuery } from "../../src/modules/message-search-worker";

let directory: string;
let db: Store;
let raw: Database;
let search: ReturnType<typeof openSearch>;
const sender = crypto.randomUUID();
const channel = crypto.randomUUID();
const other = crypto.randomUUID();
let clock = 1_000_000;

beforeAll(async () => {
  directory = await mkdtemp(join(tmpdir(), "message-search-"));
  db = openDatabase(directory);
  raw = db.$client;
  raw.run("INSERT INTO accounts (id, display_name, created_at) VALUES (?, 'Sender', 0)", [sender]);
  raw.run("INSERT INTO channels (id, name) VALUES (?, 'Search'), (?, 'Elsewhere')", [channel, other]);
  search = openSearch(join(directory, "server.db"));
});
afterAll(async () => {
  raw.close();
  await rm(directory, { recursive: true, force: true });
});
beforeEach(() => raw.run("DELETE FROM messages"));

function send(text: string, options: { channelId?: string; createdAt?: number; id?: string } = {}) {
  const id = options.id ?? crypto.randomUUID();
  raw.run("INSERT INTO messages (id, channel_id, sender_id, text, created_at) VALUES (?, ?, ?, ?, ?)",
    [id, options.channelId ?? channel, sender, text, options.createdAt ?? clock++]);
  return id;
}
const find = (term: string, extra: Partial<SearchQuery> = {}) => search({ channelId: channel, term, cutoff: 0, ...extra });
const texts = (term: string) => find(term).messages.map(({ text }) => text);

/** Follows `next` to the end, as a client paging through results would. */
function all(term: string, extra: Partial<SearchQuery> = {}) {
  const pages: SearchPage[] = [];
  let before: SearchPage["next"] | undefined;
  do {
    const page = find(term, { ...extra, ...(before ? { before } : {}) });
    pages.push(page);
    before = page.next;
  } while (before);
  return { pages, ids: pages.flatMap(({ messages }) => messages.map(({ id }) => id)) };
}

test("matches substrings anywhere in a message, ignoring case", () => {
  send("hello there");
  send("wellhello");
  send("HELLO WORLD");
  send("goodbye");
  expect(texts("hello")).toEqual(["HELLO WORLD", "wellhello", "hello there"]);
  expect(texts("HELLO")).toHaveLength(3);
  expect(texts("ellh")).toEqual(["wellhello"]);
  expect(texts("lo th")).toEqual(["hello there"]);
  expect(texts("hello there friend")).toEqual([]);
});

test("terms shorter than three characters return nothing", () => {
  send("ab");
  send("日本語");
  send("🎉🎉🎉");
  for (const term of ["a", "ab", "日本", "🎉", "🎉🎉"]) expect(find(term)).toEqual({ messages: [], next: null });
  expect(texts("🎉🎉🎉")).toEqual(["🎉🎉🎉"]);
});

test("special characters and FTS5 syntax stay literal", () => {
  send(`100% "quoted" back\\slash under_score`);
  send("100 percent");
  send("cats OR dogs");
  send("cats");
  send("a NEAR(b) c*");
  expect(texts("0% ")).toEqual([`100% "quoted" back\\slash under_score`]);
  expect(texts("00%")).toHaveLength(1);
  expect(texts("r_s")).toHaveLength(1);
  expect(texts("r%s")).toEqual([]);
  expect(texts("lit_ral")).toEqual([]);
  expect(texts(`"quoted"`)).toHaveLength(1);
  expect(texts(`% "`)).toHaveLength(1);
  expect(texts(`k\\s`)).toHaveLength(1);
  expect(texts("\\\\\\")).toEqual([]);
  expect(texts("cats OR dogs")).toEqual(["cats OR dogs"]);
  expect(texts("OR d")).toEqual(["cats OR dogs"]);
  expect(texts("NEAR(b)")).toEqual(["a NEAR(b) c*"]);
  expect(texts(" c*")).toEqual(["a NEAR(b) c*"]);
  expect(texts("ts*")).toEqual([]);
  expect(texts("^cat")).toEqual([]);
  expect(texts("-:{}")).toEqual([]);
});

test("unicode text folds case but keeps accents", () => {
  send("Ünïcode ÉCOLE café");
  send("日本語のテキスト");
  send("emoji 🎉🎉 party");
  expect(texts("école")).toHaveLength(1);
  expect(texts("ecole")).toEqual([]);
  expect(texts("ÜNÏ")).toHaveLength(1);
  expect(texts("日本語")).toHaveLength(1);
  expect(texts("のテキ")).toHaveLength(1);
  expect(texts("🎉🎉 p")).toHaveLength(1);
});

test("results include the sender, first attachment and a preview around the match", () => {
  const id = send("a".repeat(400) + " needle " + "b".repeat(400));
  raw.run("INSERT INTO attachments (message_id, position, name, size, data) VALUES (?, 0, 'first.png', 1, x'00'), (?, 1, 'second.png', 1, x'00')", [id, id]);
  send("");
  const [result, ...rest] = find("needle").messages;
  expect(rest).toEqual([]);
  expect(result).toMatchObject({ id, senderId: sender, attachmentName: "first.png", createdAt: expect.any(Number) });
  expect(result!.text).toStartWith("…");
  expect(result!.text).toEndWith("…");
  expect(result!.text).toContain(" needle ");
  expect(Array.from(result!.text.slice(1, -1))).toHaveLength(240);
  expect(result!.text.indexOf("needle")).toBe(61);
  send("short needle");
  expect(find("needle").messages[0]).toMatchObject({ text: "short needle", attachmentName: null });
});

test("whitespace inside a term must match exactly", () => {
  send("one two");
  send("one  two");
  expect(texts("e t")).toEqual(["one two"]);
  expect(texts("e  t")).toEqual(["one  two"]);
});

test("edits, deletes and channel deletion update the index", () => {
  const id = send("original wording");
  raw.run("UPDATE messages SET pinned_at = 1 WHERE id = ?", [id]);
  expect(texts("original")).toHaveLength(1);
  raw.run("UPDATE messages SET text = 'revised wording', edited_at = 1 WHERE id = ?", [id]);
  expect(texts("original")).toEqual([]);
  expect(texts("revised")).toEqual(["revised wording"]);
  raw.run("DELETE FROM messages WHERE id = ?", [id]);
  expect(texts("revised")).toEqual([]);
  expect(texts("wording")).toEqual([]);
  const temporary = crypto.randomUUID();
  raw.run("INSERT INTO channels (id, name) VALUES (?, 'Temporary')", [temporary]);
  send("cascaded away", { channelId: temporary });
  expect(find("cascaded", { channelId: temporary }).messages).toHaveLength(1);
  raw.run("DELETE FROM channels WHERE id = ?", [temporary]);
  expect(raw.query("SELECT count(*) AS count FROM message_search WHERE message_search MATCH '\"cascaded\"'").get()).toEqual({ count: 0 });
  checkSearchIndex(db);
});

test("results stay in their channel and respect the cutoff", () => {
  send("shared topic here");
  send("shared topic there", { channelId: other });
  send("shared topic in the lobby", { channelId: LOBBY });
  expect(texts("shared topic")).toEqual(["shared topic here"]);
  const old = send("ancient shared topic", { createdAt: 10 });
  expect(find("shared", { cutoff: 11 }).messages.map(({ id }) => id)).not.toContain(old);
  expect(find("shared", { cutoff: 10 }).messages.map(({ id }) => id)).toContain(old);
});

test("pages through many matches newest stored first, including shared timestamps", () => {
  const expected: string[] = [];
  for (let index = 0; index < 80; index++) {
    expected.unshift(send(`deploy note ${index}`, { createdAt: 5_000_000 + Math.floor(index / 30) }));
    send(`unrelated ${index}`, { createdAt: 5_000_000 + Math.floor(index / 30) });
  }
  const { pages, ids } = all("deploy");
  expect(ids).toEqual(expected);
  expect(pages.map(({ messages }) => messages.length)).toEqual([25, 25, 25, 5]);
  const few = all("note 7");
  expect(few.pages).toHaveLength(1);
  expect(few.ids).toHaveLength(11);
});

test("finds old matches behind many newer messages in one request", () => {
  send("an older needle", { createdAt: 1 });
  const insert = raw.query("INSERT INTO messages (id, channel_id, sender_id, text, created_at) VALUES (?, ?, ?, ?, 2)");
  raw.transaction(() => {
    for (let count = 0; count < 5000; count++) insert.run(crypto.randomUUID(), count % 2 ? other : channel, sender, "ordinary message");
  })();
  expect(find("needle")).toMatchObject({ messages: [{ text: "an older needle" }], next: null });
});

test("continues after the cursor's message is deleted", () => {
  const ids: string[] = [];
  for (let index = 0; index < 60; index++) ids.unshift(send(`topic ${index}`));
  const first = find("topic");
  expect(first.next?.id).toBe(ids[24]);
  raw.run("DELETE FROM messages WHERE id IN (?, ?)", [ids[24]!, ids[25]!]);
  const second = find("topic", { before: first.next! });
  expect(second.messages.map(({ id }) => id)).toEqual(ids.slice(26, 51));
  expect(find("topic", { before: second.next! }).messages.map(({ id }) => id)).toEqual(ids.slice(51));
  expect(find("topic", { before: { id: crypto.randomUUID(), createdAt: 0 } })).toEqual({ messages: [], next: null });
});

test("a cursor from another channel does not reveal or skip messages", () => {
  const elsewhere = send("topic elsewhere", { channelId: other });
  const older = send("topic here", { createdAt: 1 });
  send("topic newer", { createdAt: clock + 1_000_000 });
  expect(find("topic", { before: { id: elsewhere, createdAt: 2 } }).messages.map(({ id }) => id)).toEqual([older]);
});

test("a rebuild indexes messages written while the triggers were missing", () => {
  raw.run("DROP TRIGGER message_search_insert");
  send("written without the trigger");
  const indexed = () => raw.query("SELECT count(*) AS count FROM message_search WHERE message_search MATCH '\"without\"'").get();
  expect(indexed()).toEqual({ count: 0 });
  expect(() => checkSearchIndex(db)).toThrow();
  rebuildSearchIndex(db);
  checkSearchIndex(db);
  expect(indexed()).toEqual({ count: 1 });
  expect(texts("without")).toEqual(["written without the trigger"]);
  raw.run(`CREATE TRIGGER message_search_insert AFTER INSERT ON messages BEGIN
    INSERT INTO message_search (rowid, text) VALUES (NEW.rowid, NEW.text);
  END`);
  expect(raw.query("SELECT v FROM message_search_config WHERE k = 'secure-delete'").get()).toEqual({ v: 1 });
});

test("upgrading indexes existing messages", async () => {
  const root = await mkdtemp(join(tmpdir(), "message-search-migration-"));
  const migrations = join(import.meta.dir, "../../src/database/migrations");
  try {
    const before = join(root, "before");
    await cp(migrations, before, { recursive: true });
    const journalPath = join(before, "meta/_journal.json");
    const journal = JSON.parse(await readFile(journalPath, "utf8")) as { entries: { tag: string }[] };
    journal.entries = journal.entries.slice(0, journal.entries.findIndex(({ tag }) => tag === "0037_message_search"));
    await writeFile(journalPath, JSON.stringify(journal));
    const client = new Database(join(root, "server.db"));
    const migrated = drizzle(client);
    migrate(migrated, { migrationsFolder: before });
    client.run("INSERT INTO accounts (id, display_name, created_at) VALUES (?, 'Sender', 0)", [sender]);
    client.run("INSERT INTO channels (id, name) VALUES (?, 'Search')", [channel]);
    const insert = client.query("INSERT INTO messages (id, channel_id, sender_id, text, created_at) VALUES (?, ?, ?, ?, ?)");
    for (let index = 0; index < 30; index++) insert.run(crypto.randomUUID(), channel, sender, `history ${index}`, index);
    client.run("DELETE FROM messages WHERE text = 'history 3'");
    const rowsBefore = client.query("SELECT rowid, * FROM messages ORDER BY rowid").all();

    migrate(migrated, { migrationsFolder: migrations });
    expect(client.query("SELECT rowid, * FROM messages ORDER BY rowid").all()).toEqual(rowsBefore);
    client.run("INSERT INTO message_search (message_search, rank) VALUES ('integrity-check', 1)");
    client.close();
    const upgraded = openSearch(join(root, "server.db"));
    const found = upgraded({ channelId: channel, term: "history", cutoff: 0 });
    expect(found.messages).toHaveLength(25);
    expect(found.messages[0]!.text).toBe("history 29");
    expect(upgraded({ channelId: channel, term: "history", cutoff: 0, before: found.next! }).messages.map(({ text }) => text))
      .toEqual(["history 4", "history 2", "history 1", "history 0"]);
  } finally { await rm(root, { recursive: true, force: true }); }
});

test("a busy server does not slow a page that is already full", () => {
  const insert = raw.query("INSERT INTO messages (id, channel_id, sender_id, text, created_at) VALUES (?, ?, ?, ?, ?)");
  raw.transaction(() => {
    for (let index = 0; index < 3000; index++) insert.run(crypto.randomUUID(), other, sender, `needle ${index}`, index);
    for (let index = 0; index < 30; index++) insert.run(crypto.randomUUID(), channel, sender, `needle here ${index}`, 10_000 + index);
  })();
  const { pages, ids } = all("needle");
  expect(pages.map(({ messages }) => messages.length)).toEqual([25, 5]);
  expect(new Set(ids).size).toBe(30);
});
