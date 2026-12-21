import { safetyPinKey } from "./safety-pins";
import { t } from "#lib/i18n";
import Dexie, { liveQuery, type Table } from "dexie";
import { directRequest, isSameDirectMessage, type DirectMessage, type DirectMessageChange, type DirectMessageReference } from "../connection/client";
import { getIdentity } from "../identity/identity";
import { preferences } from "../preferences";
import { decodeDirectContent, directConversation, type DirectAttachment, type DirectPage, type DirectPeer } from "./direct-crypto";
import { contactRouteKey, type ContactAddress, type ContactRoute } from "./contact-routes";

/**
 * A direct message this device decrypted and verified. The archive keeps plaintext so
 * conversations outlive the server's retention and can be searched locally.
 */
export interface ArchivedDirectMessage extends DirectMessageReference {
  /** `serverId/senderId/recipientId/id` */
  key: string;
  serverId: string;
  origin?: string;
  /** The signed-in account the message was archived for. */
  ownerId: string;
  /** The device identity public key that decrypted the message. */
  identity: string;
  peerId: string;
  peerName: string;
  peerKey?: string;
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
  origin: string;
}

class DirectArchiveDatabase extends Dexie {
  declare messages: Table<ArchivedDirectMessage, string>;
  declare contacts: Table<ContactRoute, string>;

  constructor() {
    super("korero-direct-messages");
    this.version(1).stores({
      messages: "&key, [serverId+ownerId+createdAt], [serverId+ownerId+peerId+createdAt], serverId, identity",
    });
    this.version(2).stores({ contacts: "&key, identity, serverId" });
    this.version(3).stores({ contacts: "&key, identity, serverId, [identity+publicKey]" });
    this.version(4).stores({
      messages: "&key, [serverId+ownerId+createdAt], [serverId+ownerId+peerId+createdAt], serverId, identity, origin",
      contacts: "&key, identity, serverId, origin, [identity+publicKey]",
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
export function openConversation({ serverId, ownerId, connectionId, origin }: ArchiveScope, peerId: string, fresh = false) {
  const cacheKey = JSON.stringify([origin, serverId, ownerId, connectionId, peerId, getIdentity()?.publicKey]);
  let opened = fresh ? undefined : conversations.get(cacheKey);
  if (!opened) {
    opened = (async () => {
      const identity = getIdentity();
      const contact = await directRequest<DirectPeer & { ownPublicKey: string }>(connectionId, "direct.peer", { accountId: peerId });
      if (!identity || contact.accountId !== peerId) throw new Error(t("errors.conversationIdentity"));
      if (identity.publicKey !== contact.ownPublicKey) throw new Error(t("errors.reconnectIdentity"));
      const route = await database.contacts.get(contactRouteKey({ origin, serverId, ownerId, identity: identity.publicKey, peerId }));
      if (route?.publicKey && route.publicKey !== contact.publicKey) {
        void markContactKeyChanged(route).catch(() => {});
        throw new Error(t("errors.contactIdentityChanged"));
      }
      const conversation = await directConversation(serverId, ownerId, identity, contact);
      const pinKey = safetyPinKey(serverId, identity.publicKey, ownerId, peerId);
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

/** Watches the contact index without loading archived message bodies. */
export function watchContactRoutes(identity: string) {
  return liveQuery(() => database.contacts.where("identity").equals(identity).toArray());
}

function linkedRoutes(identity: string, publicKey: string | undefined) {
  return publicKey ? database.contacts.where("[identity+publicKey]").equals([identity, publicKey])
    .filter((route) => route.proved === true && !route.keyChanged).toArray() : Promise.resolve([]);
}

async function updateContact(address: ContactAddress, peerName: string, change: Partial<ContactRoute>, reopen?: "sent" | "received") {
  const key = contactRouteKey(address);
  const known = await database.contacts.get(key);
  if (known?.publicKey && change.publicKey && known.publicKey !== change.publicKey) {
    await database.contacts.put({ ...known, keyChanged: true });
    return;
  }
  if (known?.keyChanged && !change.proved) return;
  const linked = !known || change.proved || reopen ? await linkedRoutes(address.identity, change.publicKey ?? known?.publicKey) : [];
  const lastMessageAt = change.lastMessageAt === undefined ? known?.lastMessageAt : Math.max(known?.lastMessageAt ?? 0, change.lastMessageAt);
  const closed = reopen ? undefined : known?.closed ?? (!known && linked.some((route) => route.closed) ? true : undefined);
  const blocked = known?.blocked ?? (change.proved && linked.some((route) => route.blocked === true) ? true : undefined);
  await database.contacts.put({ ...address, key, ...known, peerName, ...change, lastMessageAt, closed, blocked });
  if (reopen === "received" || (reopen === "sent" && known?.proved)) {
    for (const route of linked) if (route.closed && route.key !== key) await database.contacts.update(route.key, { closed: undefined });
  }
}

/** Persists conversation actions for all known routes in one local transaction. */
export function updateContactPreferences(routes: readonly ContactRoute[], change: Pick<ContactRoute, "closed" | "blocked" | "blockConfirmed">) {
  return enqueue(() => database.transaction("rw", database.contacts, async () => {
    for (const route of routes) {
      if (getIdentity()?.publicKey !== route.identity) continue;
      const known = await database.contacts.get(route.key);
      await database.contacts.put({ ...route, ...known, ...change });
    }
  }));
}

export function acknowledgeContactUnblock(route: ContactRoute) {
  return enqueue(async () => {
    const current = await database.contacts.get(route.key);
    if (current?.blocked === false) await database.contacts.update(route.key, { blocked: undefined });
  });
}

export function reconcileContactBlock(route: ContactRoute, serverBlocked: boolean) {
  return enqueue(async () => {
    const current = await database.contacts.get(route.key);
    if (current?.blocked !== true || Boolean(current.blockConfirmed) === serverBlocked) return;
    if (serverBlocked) await database.contacts.update(route.key, { blockConfirmed: true });
    else await database.contacts.update(route.key, { blocked: undefined, blockConfirmed: undefined });
  });
}

export function rememberSentContact(scope: ArchiveScope, identity: string, peer: DirectPeer, lastMessageAt = Date.now()) {
  return enqueue(async () => {
    if (getIdentity()?.publicKey !== identity) return;
    await updateContact({ ...scope, identity, peerId: peer.accountId }, peer.displayName, { publicKey: peer.publicKey, lastMessageAt }, "sent");
  });
}

export function rememberContactProof(address: ContactAddress, peer: DirectPeer, legacyConfirmed: boolean) {
  return enqueue(async () => {
    if (getIdentity()?.publicKey !== address.identity) return;
    await updateContact(address, peer.displayName, { publicKey: peer.publicKey, proved: true, keyChanged: undefined,
      ...(legacyConfirmed ? { legacyConfirmed: true } : {}) });
  });
}

export function markContactKeyChanged(route: ContactRoute) {
  return enqueue(async () => {
    const current = await database.contacts.get(route.key);
    if (current) await database.contacts.put({ ...current, keyChanged: true });
  });
}

/** Pre-upgrade rows have no peer key. A safety-code pin must match before they can identify a merged route. */
export function backfillContactRoutes(scope: ArchiveScope, identity: string) {
  return enqueue(async () => {
    const peers = new Map<string, Pick<ArchivedDirectMessage, "peerName" | "peerKey" | "createdAt">>();
    await database.messages.where("[serverId+ownerId+createdAt]")
      .between([scope.serverId, scope.ownerId, Dexie.minKey], [scope.serverId, scope.ownerId, Dexie.maxKey])
      .filter((row) => inScope(scope, identity, row)).reverse().each(({ peerId, peerName, peerKey, createdAt }) => {
        if (!peers.has(peerId)) peers.set(peerId, { peerName, peerKey, createdAt });
      });
    for (const [peerId, row] of peers) {
      await updateContact({ ...scope, identity, peerId }, row.peerName,
        { lastMessageAt: row.createdAt, ...(row.peerKey ? { publicKey: row.peerKey } : {}) });
    }
  });
}

/** Seed retained conversations on a device whose local archive is empty or incomplete. */
export async function backfillRetainedContacts(scope: ArchiveScope, identity: string, isCurrent: () => boolean,
  watchChanges: (listener: (change: DirectMessageChange) => void) => () => void) {
  const recent = await directRequest<{ accountId: string }[]>(scope.connectionId, "direct.inbox");
  for (const { accountId } of recent) {
    if (!isCurrent() || getIdentity()?.publicKey !== identity) return;
    const route = await database.contacts.get(contactRouteKey({ ...scope, identity, peerId: accountId }));
    if (route?.lastMessageAt !== undefined) continue;
    const changes: DirectMessageChange[] = [];
    const stop = watchChanges((change) => changes.push(change));
    try {
      const page = await directRequest<DirectPage>(scope.connectionId, "direct.history", { accountId });
      if (!isCurrent() || getIdentity()?.publicKey !== identity) return;
      const related = page.messages.filter((message) => peerOf(scope.ownerId, message) === accountId &&
        (message.senderId === scope.ownerId || message.recipientId === scope.ownerId));
      await archiveMessages(scope, withoutDeleted(related, changes));
    } finally { stop(); }
  }
}

function inScope(scope: Pick<ArchiveScope, "origin">, identity: string | undefined, row: ArchivedDirectMessage) {
  return row.identity === identity && (!row.origin || row.origin === scope.origin);
}

async function decrypt(scope: ArchiveScope, message: DirectMessage, expectedKey?: string): Promise<ArchivedDirectMessage | undefined> {
  const peerId = peerOf(scope.ownerId, message);
  const identity = getIdentity();
  if (!identity || peerId === scope.ownerId) return undefined;
  try {
    const { peer, conversation } = await openConversation(scope, peerId);
    if (expectedKey && peer.publicKey !== expectedKey) return undefined;
    const { text, html, stickerId, attachments } = decodeDirectContent(await conversation.decrypt(message));
    return {
      key: archiveKey(scope.serverId, message), serverId: scope.serverId, ownerId: scope.ownerId, identity: identity.publicKey,
      origin: scope.origin, id: message.id, senderId: message.senderId, recipientId: message.recipientId, peerId, peerName: peer.displayName, peerKey: peer.publicKey,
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
export function archiveMessages(scope: ArchiveScope, messages: readonly DirectMessage[],
  { expectedKey, live = false }: { expectedKey?: string; live?: boolean } = {}) {
  return enqueue(async () => {
    const failed: DirectMessage[] = [];
    const entries: ArchivedDirectMessage[] = [];
    const accepted: DirectMessage[] = [];
    const stored = await database.messages.bulkGet(messages.map((message) => archiveKey(scope.serverId, message)));
    for (const [index, message] of messages.entries()) {
      const known = stored[index];
      if (known && !inScope(scope, getIdentity()?.publicKey, known)) continue;
      if (known?.peerKey && (known.editedAt ?? 0) >= (message.editedAt ?? 0)) continue;
      const entry = await decrypt(scope, message, expectedKey);
      if (!entry) {
        failed.push(message);
        continue;
      }
      if (entry.senderId !== scope.ownerId && await isBlockedMessage(scope, entry)) continue;
      entries.push(entry);
      if (live && !known && !message.editedAt) accepted.push(message);
    }
    if (entries.length) {
      await database.transaction("rw", database.messages, database.contacts, async () => {
        const known = await database.messages.bulkGet(entries.map(({ key }) => key));
        // Keep a newer edit already stored. History pages can be older than live edits.
        for (const [index, row] of entries.entries()) {
          if ((known[index]?.editedAt ?? 0) > (row.editedAt ?? 0)) continue;
          await database.messages.put(row);
          if (getIdentity()?.publicKey !== row.identity) continue;
          const reopen = live && !known[index] && !row.editedAt ? (row.senderId === row.ownerId ? "sent" : "received") : undefined;
          await updateContact({ ...scope, identity: row.identity, peerId: row.peerId }, row.peerName,
            { publicKey: row.peerKey, lastMessageAt: row.createdAt }, reopen);
        }
      });
    }
    return { failed, accepted };
  });
}

async function isBlockedMessage(scope: ArchiveScope, row: ArchivedDirectMessage) {
  const route = await database.contacts.get(contactRouteKey({ ...scope, identity: row.identity, peerId: row.peerId }));
  if (route?.blocked === true) return true;
  return (await linkedRoutes(row.identity, row.peerKey)).some(({ blocked }) => blocked === true);
}

/** A message's decrypted text, or its first file's name when it has no text, once `archiveMessages` has stored it. */
export async function archivedText(serverId: string, message: DirectMessageReference) {
  const archived = await database.messages.get(archiveKey(serverId, message));
  return archived?.text || archived?.attachments?.[0]?.name;
}

/** Applies a live edit or delete. An edit of a message missing from the archive needs its `createdAt`. */
export function archiveChange(scope: ArchiveScope, change: DirectMessageChange) {
  const key = archiveKey(scope.serverId, change.message);
  return enqueue(async () => {
    const known = await database.messages.get(key);
    if (known && !inScope(scope, getIdentity()?.publicKey, known)) return;
    if (change.type === "delete") {
      if (known) await database.messages.delete(key);
      return;
    }
    const createdAt = known?.createdAt ?? change.message.createdAt;
    if (createdAt === undefined) return;
    const entry = await decrypt(scope, { ...change.message, createdAt });
    if (entry && (known?.editedAt ?? 0) <= (entry.editedAt ?? 0) &&
      (entry.senderId === scope.ownerId || !await isBlockedMessage(scope, entry))) await database.messages.put(entry);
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
function conversationRange(scope: Pick<ArchiveScope, "serverId" | "ownerId" | "origin">, peerId: string, { from, before }: ArchiveBounds,
  identity = getIdentity()?.publicKey) {
  const prefix = [scope.serverId, scope.ownerId, peerId];
  const range = database.messages.where("[serverId+ownerId+peerId+createdAt]")
    .between([...prefix, from?.createdAt ?? Dexie.minKey], [...prefix, before?.createdAt ?? Dexie.maxKey], true, true)
    .filter((row) => inScope(scope, identity, row));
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

/** A bounded chronological window across the verified routes, including locally retained offline routes. */
export function watchContactMessages(routes: readonly ContactRoute[], limit: number) {
  return liveQuery(async () => {
    const pages = await Promise.all(routes.map(async (route) => {
      const rows = await conversationRange(route, route.peerId, {}, route.identity)
        // Rows from before peer keys were recorded need a matching safety-code pin to join a linked contact.
        .filter((row) => row.peerKey ? row.peerKey === route.publicKey : route.legacyConfirmed === true || !route.proved)
        .reverse().limit(limit + 1).toArray();
      return rows.map((message) => ({ message, route }));
    }));
    const rows = pages.flat().sort((a, b) => a.message.createdAt - b.message.createdAt || a.message.key.localeCompare(b.message.key));
    return { rows: rows.slice(-limit), more: rows.length > limit };
  });
}

/** Finds archived messages containing `query` across every server this identity used, newest first. */
export async function searchArchive(identity: string, query: string, limit = 50) {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return [];
  const found = await database.messages.where("identity").equals(identity).filter(({ folded }) => folded.includes(needle)).toArray();
  return found.sort((a, b) => b.createdAt - a.createdAt || b.key.localeCompare(a.key)).slice(0, limit);
}

/**
 * Removes the archive saved through a server address this device no longer saves. Rows are
 * matched by address because a server reports its own ID and could claim another server's.
 * Rows archived before addresses were recorded only carry that reported ID, so they are
 * removed only when `legacyServerId` is set: the caller must know no other connection uses that ID.
 */
export function forgetServerArchive(origin: string, legacyServerId?: string) {
  return enqueue(() => database.transaction("rw", database.messages, database.contacts, async () => {
    await database.messages.where("origin").equals(origin).delete();
    await database.contacts.where("origin").equals(origin).delete();
    if (legacyServerId) await database.messages.where("serverId").equals(legacyServerId).filter((row) => !row.origin).delete();
  }));
}

/** Removes messages decrypted by an identity that signed out of this device. */
export function forgetIdentityArchive(publicKey: string) {
  conversations.clear();
  return enqueue(() => database.transaction("rw", database.messages, database.contacts, async () => {
    await database.messages.where("identity").equals(publicKey).delete();
    await database.contacts.where("identity").equals(publicKey).delete();
  }));
}
