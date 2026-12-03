import { t } from "#lib/i18n";
import Dexie, { liveQuery, type Table } from "dexie";
import { directRequest, isSameDirectMessage, type DirectMessage, type DirectMessageChange, type DirectMessageReference } from "../connection/client";
import { getIdentity } from "../identity/identity";
import { preferences } from "../preferences";
import { decodeDirectContent, directConversation, type DirectAttachment, type DirectPeer } from "./direct-crypto";

/**
 * A direct message this device decrypted and verified. The archive keeps plaintext so
 * conversations outlive the server's retention and can be searched locally.
 */
export interface ArchivedDirectMessage extends DirectMessageReference {
  /** `serverId/senderId/recipientId/id` */
  key: string;
  serverId: string;
  /** The signed-in account the message was archived for. */
  ownerId: string;
  /** The device identity public key that decrypted the message. */
  identity: string;
  peerId: string;
  peerName: string;
  createdAt: number;
  editedAt: number | null;
  text: string;
  html?: string;
  /** A custom sticker sent on its own, with empty `text`. */
  stickerId?: string;
  /** Files sent with the message, with the keys that decrypt them. */
  attachments?: DirectAttachment[];
  /** Lowercased `text` for substring search. */
  folded: string;
}

/** Identifies one signed-in session whose direct messages are archived. */
export interface ArchiveScope {
  serverId: string;
  ownerId: string;
  connectionId: string;
}

class DirectArchiveDatabase extends Dexie {
  declare messages: Table<ArchivedDirectMessage, string>;

  constructor() {
    super("korero-direct-messages");
    this.version(1).stores({
      messages: "&key, [serverId+ownerId+createdAt], [serverId+ownerId+peerId+createdAt], serverId, identity",
    });
  }
}

const database = new DirectArchiveDatabase();
type Conversation = Awaited<ReturnType<typeof directConversation>>;
export type OpenedConversation = { peer: DirectPeer; conversation: Conversation; pinKey: string; verified: boolean };
const conversations = new Map<string, Promise<OpenedConversation>>();
const maxCachedConversations = 200;
// Writes run in order so a late decryption cannot revive a message deleted after it arrived.
let writes = Promise.resolve();

function archiveKey(serverId: string, { senderId, recipientId, id }: DirectMessageReference) {
  return `${serverId}/${senderId}/${recipientId}/${id}`;
}

function peerOf(ownerId: string, { senderId, recipientId }: DirectMessageReference) {
  return senderId === ownerId ? recipientId : senderId;
}

function enqueue<T>(work: () => Promise<T>) {
  const result = writes.then(work);
  writes = result.then(() => undefined, () => undefined);
  return result;
}

/**
 * Resolves the contact's identity and derives the conversation keys. It fails when the
 * contact's identity differs from a safety code verified on this device.
 */
export function openConversation({ serverId, ownerId, connectionId }: ArchiveScope, peerId: string) {
  const cacheKey = `${serverId}/${ownerId}/${connectionId}/${peerId}`;
  let opened = conversations.get(cacheKey);
  if (!opened) {
    opened = (async () => {
      const identity = getIdentity();
      const contact = await directRequest<DirectPeer & { ownPublicKey: string }>(connectionId, "direct.peer", { accountId: peerId });
      if (!identity || contact.accountId !== peerId) throw new Error(t("errors.conversationIdentity"));
      if (identity.publicKey !== contact.ownPublicKey) throw new Error(t("errors.reconnectIdentity"));
      const conversation = await directConversation(serverId, ownerId, identity, contact);
      const pinKey = `direct-safety-code:${JSON.stringify([serverId, identity.publicKey, ownerId, peerId])}`;
      const pinned = await preferences.local.get(pinKey);
      if (pinned && pinned.value !== conversation.safetyCode) {
        throw new Error(t("errors.contactIdentityChanged"));
      }
      return { peer: contact, conversation, pinKey, verified: Boolean(pinned) };
    })();
    // A failure, such as a dropped connection, must not stick.
    opened.catch(() => { if (conversations.get(cacheKey) === opened) conversations.delete(cacheKey); });
    conversations.set(cacheKey, opened);
    if (conversations.size > maxCachedConversations) conversations.delete(conversations.keys().next().value!);
  }
  return opened;
}

async function decrypt(scope: ArchiveScope, message: DirectMessage): Promise<ArchivedDirectMessage | undefined> {
  const peerId = peerOf(scope.ownerId, message);
  const identity = getIdentity();
  if (!identity || peerId === scope.ownerId) return undefined;
  try {
    const { peer, conversation } = await openConversation(scope, peerId);
    const { text, html, stickerId, attachments } = decodeDirectContent(await conversation.decrypt(message));
    return {
      key: archiveKey(scope.serverId, message), serverId: scope.serverId, ownerId: scope.ownerId, identity: identity.publicKey,
      id: message.id, senderId: message.senderId, recipientId: message.recipientId, peerId, peerName: peer.displayName,
      createdAt: message.createdAt, editedAt: message.editedAt ?? null, text, ...(html ? { html } : {}), ...(stickerId ? { stickerId } : {}),
      ...(attachments?.length ? { attachments } : {}), folded: text.toLocaleLowerCase(),
    };
  } catch {
    // Unverifiable packets stay out of the archive. The conversation reports them.
    return undefined;
  }
}

/**
 * Decrypts and stores packets from history, live delivery or the offline queue. Returns the
 * packets that could not be verified or decrypted.
 */
export function archiveMessages(scope: ArchiveScope, messages: readonly DirectMessage[]) {
  return enqueue(async () => {
    const failed: DirectMessage[] = [];
    const entries: ArchivedDirectMessage[] = [];
    const stored = await database.messages.bulkGet(messages.map((message) => archiveKey(scope.serverId, message)));
    for (const [index, message] of messages.entries()) {
      const known = stored[index];
      if (known && (known.editedAt ?? 0) >= (message.editedAt ?? 0)) continue;
      const entry = await decrypt(scope, message);
      if (entry) entries.push(entry);
      else failed.push(message);
    }
    if (entries.length) {
      await database.transaction("rw", database.messages, async () => {
        const known = await database.messages.bulkGet(entries.map(({ key }) => key));
        // Keep a newer edit already stored. History pages can be older than live edits.
        const fresh = entries.filter((entry, index) => (known[index]?.editedAt ?? 0) <= (entry.editedAt ?? 0));
        if (fresh.length) await database.messages.bulkPut(fresh);
      });
    }
    return failed;
  });
}

/** A message's decrypted text, or its first file's name when it has no text, once `archiveMessages` has stored it. */
export async function archivedText(serverId: string, message: DirectMessageReference) {
  const archived = await database.messages.get(archiveKey(serverId, message));
  return archived?.text || archived?.attachments?.[0]?.name;
}

/** Applies a live edit or delete. An edit of a message missing from the archive needs its `createdAt`. */
export function archiveChange(scope: ArchiveScope, change: DirectMessageChange) {
  const key = archiveKey(scope.serverId, change.message);
  if (change.type === "delete") return enqueue(() => database.messages.delete(key));
  return enqueue(async () => {
    const known = await database.messages.get(key);
    const createdAt = known?.createdAt ?? change.message.createdAt;
    if (createdAt === undefined) return;
    const entry = await decrypt(scope, { ...change.message, createdAt });
    if (entry && (known?.editedAt ?? 0) <= (entry.editedAt ?? 0)) await database.messages.put(entry);
  });
}

/** Drops packets the caller saw deleted while a history page was in flight. */
export function withoutDeleted(messages: DirectMessage[], changes: readonly DirectMessageChange[]) {
  const deleted = changes.filter(({ type }) => type === "delete").map(({ message }) => message);
  return messages.filter((message) => !deleted.some((reference) => isSameDirectMessage(message, reference)));
}

export type ArchiveCursor = Pick<ArchivedDirectMessage, "createdAt" | "key">;
type ArchiveBounds = { from?: ArchiveCursor; before?: ArchiveCursor };

/** Indexed by timestamp; the primary key breaks ties when a page splits a millisecond. */
function conversationRange({ serverId, ownerId }: ArchiveScope, peerId: string, { from, before }: ArchiveBounds) {
  const scope = [serverId, ownerId, peerId];
  const range = database.messages.where("[serverId+ownerId+peerId+createdAt]")
    .between([...scope, from?.createdAt ?? Dexie.minKey], [...scope, before?.createdAt ?? Dexie.maxKey], true, true);
  return from || before ? range.filter(({ key, createdAt }) => (!from || createdAt !== from.createdAt || key >= from.key) &&
      (!before || createdAt !== before.createdAt || key < before.key)) : range;
}

/** Pages backwards from the most recent record or from a previously loaded page. */
export async function readConversationPage(scope: ArchiveScope, peerId: string, limit: number, before?: ArchiveCursor) {
  const rows = await conversationRange(scope, peerId, { before }).reverse().limit(limit + 1).toArray();
  return { messages: rows.slice(0, limit).reverse(), more: rows.length > limit };
}

/** Watches a stable historical page or a bounded tail that rolls forward as live messages come in. */
export function watchConversationRange(scope: ArchiveScope, peerId: string, bounds: ArchiveBounds, limit?: number) {
  return liveQuery(() => {
    const range = conversationRange(scope, peerId, bounds);
    return (limit === undefined ? range : range.limit(limit)).toArray();
  });
}

export function watchConversationTail(scope: ArchiveScope, peerId: string, limit: number) {
  return liveQuery(() => readConversationPage(scope, peerId, limit));
}

/** Finds archived messages containing `query` across every conversation, newest first. */
export async function searchArchive(serverId: string, ownerId: string, query: string, limit = 50) {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return [];
  return database.messages.where("[serverId+ownerId+createdAt]")
    .between([serverId, ownerId, Dexie.minKey], [serverId, ownerId, Dexie.maxKey])
    .reverse().filter(({ folded }) => folded.includes(needle)).limit(limit).toArray();
}

/** Removes the archive for a server this device no longer saves. */
export function forgetServerArchive(serverId: string) {
  return enqueue(() => database.messages.where("serverId").equals(serverId).delete());
}

/** Removes messages decrypted by an identity that signed out of this device. */
export function forgetIdentityArchive(publicKey: string) {
  conversations.clear();
  return enqueue(() => database.messages.where("identity").equals(publicKey).delete());
}
