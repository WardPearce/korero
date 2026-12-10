/**
 * Compares the previous scan-based message search with the FTS5 trigram search.
 *
 *   bun scripts/bench-message-search.ts [message counts...]   (default: 10000 100000 1000000)
 *
 * Each dataset spreads messages over ten channels: the "busy" channel holds half of them, the "quiet" channel 2%.
 * Text is built from a Zipf-distributed vocabulary, so common words appear in many messages and rare ones in few.
 */
import { Database } from "bun:sqlite";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openDatabase } from "../src/database";
import { openSearch, type SearchPage, type SearchQuery } from "../src/modules/message-search-worker";

type Cursor = { id: string; createdAt: number };

/** The search this change replaces, unchanged apart from counting queries and rows read. */
function openLegacySearch(databasePath: string) {
  const scanLimit = 2048;
  const pageSize = 25;
  const db = new Database(databasePath, { readonly: true, strict: true });
  db.run("PRAGMA busy_timeout = 250");
  const candidates = (before: boolean) => db.query<Cursor & { match: number }, Record<string, string | number>>(`
    SELECT id, created_at AS createdAt,
      CASE WHEN text LIKE $pattern ESCAPE '\\' THEN instr(lower(text), lower($term)) ELSE 0 END AS match
    FROM messages INDEXED BY messages_channel
    WHERE channel_id = $channelId AND created_at >= $cutoff
      ${before ? "AND (created_at, id) < ($createdAt, $id)" : ""}
    ORDER BY created_at DESC, id DESC LIMIT ${scanLimit + 1}
  `);
  const first = candidates(false);
  const older = candidates(true);
  const preview = db.query<{ senderId: string; attachmentName: string | null; text: string }, { id: string; start: number }>(`
    SELECT sender_id AS senderId, attachments.name AS attachmentName,
      (CASE WHEN $start > 1 THEN '…' ELSE '' END) || substr(messages.text, $start, 240) ||
      (CASE WHEN length(messages.text) >= $start + 240 THEN '…' ELSE '' END) AS text
    FROM messages LEFT JOIN attachments ON attachments.message_id = messages.id AND attachments.position = 0
    WHERE messages.id = $id
  `);
  const stats = { queries: 0, rows: 0 };
  const search = db.transaction(({ channelId, term, cutoff, before }: SearchQuery): SearchPage => {
    const pattern = "%" + term.replace(/[\\%_]/g, (character) => "\\" + character) + "%";
    const rows = (before ? older : first).iterate({ channelId, term, cutoff, pattern, ...before });
    stats.queries++;
    const messages: SearchPage["messages"] = [];
    let scanned = 0;
    let lastScanned: Cursor | null = null;
    for (const { id, createdAt, match } of rows) {
      if (scanned === scanLimit || (match && messages.length === pageSize)) return { messages, next: lastScanned };
      scanned++;
      stats.rows++;
      lastScanned = { id, createdAt };
      if (match) {
        stats.queries++;
        messages.push({ ...lastScanned, ...preview.get({ id, start: Math.max(1, match - 60) })! });
      }
    }
    return { messages, next: null };
  });
  return { search, stats, close: () => db.close() };
}

// Deterministic data, so runs are comparable.
// mulberry32: a plain LCG correlates successive draws, which skewed which words each channel got.
let seed = 42;
function random() {
  let value = (seed = (seed + 0x6d2b79f5) | 0);
  value = Math.imul(value ^ (value >>> 15), value | 1);
  value ^= value + Math.imul(value ^ (value >>> 7), value | 61);
  return ((value ^ (value >>> 14)) >>> 0) / 2 ** 32;
}
const syllables = ["ka", "lo", "mi", "re", "su", "ta", "no", "vi", "pe", "da", "ra", "to", "be", "ni", "go", "hu"];
const vocabulary = Array.from({ length: 20000 }, (_, index) => {
  let word = "";
  for (let rest = index + 1; rest > 0; rest = Math.floor(rest / syllables.length)) word += syllables[rest % syllables.length];
  return word;
});
const harmonic = vocabulary.reduce((sum, _, index) => sum + 1 / (index + 1), 0);
const cumulative: number[] = [];
vocabulary.reduce((sum, _, index) => (cumulative[index] = sum + 1 / (index + 1) / harmonic), 0);
function word() {
  const target = random();
  let low = 0;
  let high = cumulative.length - 1;
  while (low < high) { const mid = (low + high) >> 1; if (cumulative[mid]! < target) low = mid + 1; else high = mid; }
  return vocabulary[low]!;
}
const sentence = () => Array.from({ length: 3 + Math.floor(random() * 15) }, word).join(" ");

const channels = Array.from({ length: 10 }, () => crypto.randomUUID());
const busy = channels[0]!;
const quiet = channels[9]!;
const pickChannel = () => { const roll = random(); return roll < 0.5 ? busy : roll < 0.98 ? channels[1 + Math.floor(random() * 8)]! : quiet; };

// Search needs at least 3 characters. Words from index 16 on have at least two syllables (4 characters).
const terms = [
  { label: "most common word + 1 letter", term: vocabulary[0]! + vocabulary[1]![0] },
  { label: "common word (~5% of messages)", term: vocabulary[16]! },
  { label: "uncommon word (~0.5%)", term: vocabulary[200]! },
  { label: "rare word (20 messages)", term: "xylophonic" },
  { label: "no match", term: "zqzqzq" },
];

/** Deep paging is measured up to this many requests: 1,000 results at 25 per page. */
const maxPages = 40;
const median = (values: number[]) => values.toSorted((a, b) => a - b)[Math.floor(values.length / 2)]!;
const bytes = (value: number) => `${(value / 2 ** 20).toFixed(1)} MiB`;

type Message = [id: string, channelId: string, sender: string, text: string, createdAt: number];

/** Opens a migrated database holding `rows`, and times the inserts. */
function populate(directory: string, rows: Message[], sender: string, indexed: boolean) {
  const db = openDatabase(directory);
  const raw = db.$client;
  raw.run("INSERT INTO accounts (id, display_name, created_at) VALUES (?, 'Bench', 0)", [sender]);
  for (const [index, id] of channels.entries()) raw.run("INSERT INTO channels (id, name) VALUES (?, ?)", [id, `bench ${index}`]);
  if (!indexed) raw.run("DROP TRIGGER message_search_insert");
  const insert = raw.query("INSERT INTO messages (id, channel_id, sender_id, text, created_at) VALUES (?, ?, ?, ?, ?)");
  const started = Date.now();
  // Batches of 1,000, like a busy server's many short transactions rather than one huge one.
  for (let offset = 0; offset < rows.length; offset += 1000) {
    raw.transaction(() => { for (const row of rows.slice(offset, offset + 1000)) insert.run(...row); })();
  }
  return { db, raw, insertMs: Date.now() - started };
}

async function run(count: number) {
  const directory = await mkdtemp(join(tmpdir(), "search-bench-"));
  const plainDirectory = await mkdtemp(join(tmpdir(), "search-bench-plain-"));
  try {
    const sender = crypto.randomUUID();
    const rare = new Set(Array.from({ length: 20 }, () => Math.floor(random() * count)));
    const rows: Message[] = Array.from({ length: count }, (_, index) => [crypto.randomUUID(), pickChannel(), sender,
      rare.has(index) ? `${sentence()} xylophonic ${sentence()}` : sentence(),
      // Every tenth message shares its timestamp with the next, as bursts do.
      1_700_000_000_000 + index - (index % 10 === 1 ? 1 : 0)]);
    const plain = populate(plainDirectory, rows, sender, false);
    plain.raw.close();
    const { db, raw, insertMs } = populate(directory, rows, sender, true);
    let written = Date.now();
    raw.run("PRAGMA wal_checkpoint(TRUNCATE)");
    raw.run("ANALYZE");
    const size = (pattern: string) => raw.query<{ size: number }, [string]>("SELECT coalesce(sum(pgsize), 0) AS size FROM dbstat WHERE name LIKE ?").get(pattern)!.size;
    const textBytes = raw.query<{ size: number }, []>("SELECT sum(length(CAST(text AS BLOB))) AS size FROM messages").get()!.size;
    written = Date.now();
    raw.run("INSERT INTO message_search (message_search) VALUES ('rebuild')");
    const rebuildMs = Date.now() - written;
    raw.run("PRAGMA wal_checkpoint(TRUNCATE)");
    console.log(`\n## ${count.toLocaleString("en")} messages`);
    console.log(`busy channel ${raw.query<{ n: number }, [string]>("SELECT count(*) AS n FROM messages WHERE channel_id = ?").get(busy)!.n}, `
      + `quiet channel ${raw.query<{ n: number }, [string]>("SELECT count(*) AS n FROM messages WHERE channel_id = ?").get(quiet)!.n} messages`);
    console.log(`message text ${bytes(textBytes)}, messages table ${bytes(size("messages"))}, search index ${bytes(size("message_search%"))}`);
    console.log(`inserts: ${(plain.insertMs * 1000 / count).toFixed(1)} µs/message without the index, `
      + `${(insertMs * 1000 / count).toFixed(1)} µs/message with it; full rebuild (migration backfill) ${rebuildMs} ms`);

    const path = join(directory, "server.db");
    const current = openSearch(path);
    const legacy = openLegacySearch(path);
    const matching = raw.query<{ n: number }, [string]>("SELECT count(*) AS n FROM message_search WHERE message_search MATCH ?");
    console.log("\n| channel | term | old: first page | old: queries / rows read | old: up to 40 requests | new: first page | server-wide index matches | new: up to 40 pages |");
    console.log("|---|---|---|---|---|---|---|---|");
    for (const [name, channelId] of [["busy", busy], ["quiet", quiet]] as const) {
      for (const { label, term } of terms) {
        const query = { channelId, term, cutoff: 0 };
        // Old first page: the client keeps requesting windows until a page has a result or the history ends.
        const oldFirst: number[] = [];
        let oldWork = "";
        for (let repeat = 0; repeat < 3; repeat++) {
          legacy.stats.queries = legacy.stats.rows = 0;
          const started = Bun.nanoseconds();
          let page = legacy.search(query);
          while (!page.messages.length && page.next) page = legacy.search({ ...query, before: page.next });
          oldFirst.push((Bun.nanoseconds() - started) / 1e6);
          oldWork = `${legacy.stats.queries} / ${legacy.stats.rows}`;
        }
        const started = Bun.nanoseconds();
        let oldPages = 1;
        for (let page = legacy.search(query); page.next && oldPages < maxPages; oldPages++) page = legacy.search({ ...query, before: page.next });
        const oldAll = (Bun.nanoseconds() - started) / 1e6;
        const newFirst: number[] = [];
        for (let repeat = 0; repeat < 5; repeat++) {
          const begun = Bun.nanoseconds();
          let page = current(query);
          while (!page.messages.length && page.next) page = current({ ...query, before: page.next });
          newFirst.push((Bun.nanoseconds() - begun) / 1e6);
        }
        const begun = Bun.nanoseconds();
        let pages = 0;
        for (let page = current(query); page.next && pages + 1 < maxPages; pages++) page = current({ ...query, before: page.next });
        const newAll = (Bun.nanoseconds() - begun) / 1e6;
        const reads = matching.get(`"${term}"`)!.n.toLocaleString("en");
        console.log(`| ${name} | ${label} \`${term}\` | ${median(oldFirst).toFixed(1)} ms | ${oldWork} | ${oldAll.toFixed(0)} ms (${oldPages}) `
          + `| ${median(newFirst).toFixed(1)} ms | ${reads} | ${newAll.toFixed(0)} ms (${pages + 1} pages) |`);
      }
    }
    legacy.close();
    raw.close();
  } finally {
    await rm(directory, { recursive: true, force: true });
    await rm(plainDirectory, { recursive: true, force: true });
  }
}

const counts = process.argv.slice(2).map(Number);
for (const count of counts.length ? counts : [10_000, 100_000, 1_000_000]) await run(count);
