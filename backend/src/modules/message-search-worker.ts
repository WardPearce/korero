import { Database } from "bun:sqlite";

declare const self: Worker;

type Cursor = { id: string; createdAt: number };
type Preview = Cursor & { senderId: string; text: string; attachmentName: string | null };
export type SearchPage = { messages: Preview[]; next: Cursor | null };
export type SearchQuery = { channelId: string; term: string; cutoff: number; before?: Cursor };
export type SearchJob = SearchQuery & { accountId: string; databasePath: string };
export type SearchResult = { accountId: string; page?: SearchPage };

type Row = Cursor & { senderId: string; text: string };

/** The trigram index cannot look up shorter terms. */
export const minimumSearchLength = 3;
const pageSize = 25;
const previewLength = 240;
const previewLead = 60;

/** Locates the match for the preview. Close to the trigram tokenizer's case folding. */
const fold = (text: string) => text.toLowerCase();

/** Up to 240 characters that start a little before the match. */
function preview(text: string, term: string) {
  const characters = Array.from(text);
  const at = fold(text).indexOf(fold(term));
  // Folding rarely changes a string's length, so count characters before the match in the folded text.
  const start = at > 0 ? Math.max(0, Array.from(fold(text).slice(0, at)).length - previewLead) : 0;
  return (start ? "…" : "") + characters.slice(start, start + previewLength).join("") + (characters.length > start + previewLength ? "…" : "");
}

/**
 * Searches the `message_search` trigram index. A quoted FTS5 phrase matches its exact characters, so operators, `%`,
 * `_` and backslashes in the term stay literal.
 *
 * Results are newest first by `rowid`, which follows the order messages were stored in. FTS5 returns matches in that
 * order without sorting them and applies the cursor itself, so a query stops once it has a page of matches in the
 * channel, however many messages match elsewhere or further back.
 */
export function openSearch(databasePath: string) {
  const db = new Database(databasePath, { readonly: true, strict: true });
  db.run("PRAGMA busy_timeout = 250");
  // CROSS JOIN keeps the index as the outer loop, so SQLite walks matches rather than the channel.
  const matches = (before: boolean) => db.query<Row, Record<string, string | number>>(`
    SELECT messages.id, messages.created_at AS createdAt, messages.sender_id AS senderId, messages.text
    FROM message_search CROSS JOIN messages ON messages.rowid = message_search.rowid
    WHERE message_search MATCH $phrase ${before ? "AND message_search.rowid < $below" : ""}
      AND messages.channel_id = $channelId AND messages.created_at >= $cutoff
    ORDER BY message_search.rowid DESC LIMIT ${pageSize + 1}
  `);
  const queries = [matches(false), matches(true)];
  const cursorRow = db.query<{ rowid: number }, { channelId: string; id: string }>(
    "SELECT rowid FROM messages WHERE id = $id AND channel_id = $channelId");
  // A cursor's message may be deleted between pages. Continue from the channel's next older message, inclusive.
  const olderRow = db.query<{ rowid: number }, { channelId: string } & Cursor>(`
    SELECT rowid FROM messages INDEXED BY messages_channel
    WHERE channel_id = $channelId AND (created_at, id) < ($createdAt, $id) ORDER BY created_at DESC, id DESC LIMIT 1
  `);
  const attachmentNames = db.query<{ id: string; name: string }, { ids: string }>(`
    SELECT message_id AS id, name FROM attachments WHERE position = 0 AND message_id IN (SELECT value FROM json_each($ids))
  `);

  return ({ channelId, term, cutoff, before }: SearchQuery): SearchPage => {
    if (Array.from(term).length < minimumSearchLength) return { messages: [], next: null };
    let below: number | undefined;
    if (before) {
      const cursor = cursorRow.get({ channelId, id: before.id });
      const older = cursor ? undefined : olderRow.get({ channelId, ...before });
      if (!cursor && !older) return { messages: [], next: null };
      below = cursor ? cursor.rowid : older!.rowid + 1;
    }
    const rows = queries[Number(below !== undefined)]!.all({
      phrase: `"${term.replaceAll('"', '""')}"`, channelId, cutoff, ...(below === undefined ? {} : { below }),
    });
    const page = rows.slice(0, pageSize);
    const last = page.at(-1);
    const names = new Map(page.length ? attachmentNames.all({ ids: JSON.stringify(page.map(({ id }) => id)) }).map(({ id, name }) => [id, name]) : []);
    return {
      messages: page.map(({ text, ...row }) => ({ ...row, text: preview(text, term), attachmentName: names.get(row.id) ?? null })),
      next: rows.length > pageSize && last ? { id: last.id, createdAt: last.createdAt } : null,
    };
  };
}

if (!Bun.isMainThread) {
  let search: ReturnType<typeof openSearch> | undefined;
  self.onmessage = ({ data }: MessageEvent<SearchJob>) => {
    const { accountId, databasePath } = data;
    const result: SearchResult = { accountId };
    try {
      search ??= openSearch(databasePath);
      result.page = search(data);
    } catch (error) {
      console.error("Message search failed", error);
    }
    self.postMessage(result);
  };
}
