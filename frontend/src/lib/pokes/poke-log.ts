import Dexie, { liveQuery, type Table } from "dexie";

/**
 * A poke sent or received on this device. The server keeps no record of pokes, so this local
 * log is what lets a direct conversation show that someone tried to get your attention.
 */
export interface LoggedPoke {
  /** `origin/serverId/ownerId/peerId/id`, or `serverId/ownerId/peerId/id` for entries logged before addresses were recorded. */
  key: string;
  /** The server address the poke was sent or received through. Missing on older entries. */
  origin?: string;
  serverId: string;
  /** The signed-in account the poke was logged for. */
  ownerId: string;
  peerId: string;
  id: string;
  direction: "sent" | "received";
  message?: string;
  createdAt: number;
}

class PokeLogDatabase extends Dexie {
  declare pokes: Table<LoggedPoke, string>;

  constructor() {
    super("korero-pokes");
    this.version(1).stores({ pokes: "&key, [serverId+ownerId+peerId+createdAt], serverId" });
    this.version(2).stores({ pokes: "&key, [serverId+ownerId+peerId+createdAt], serverId, origin" });
  }
}

const database = new PokeLogDatabase();
/** Older entries are dropped so a busy conversation cannot grow the log without bound. */
const perConversation = 100;

/**
 * A server reports its own ID and could claim another server's, so entries are also matched by
 * address. Entries logged before addresses were recorded match any address.
 */
function range(origin: string, serverId: string, ownerId: string, peerId: string) {
  return database.pokes.where("[serverId+ownerId+peerId+createdAt]")
    .between([serverId, ownerId, peerId, Dexie.minKey], [serverId, ownerId, peerId, Dexie.maxKey])
    .filter((entry) => !entry.origin || entry.origin === origin);
}

export async function logPoke(entry: Omit<LoggedPoke, "key"> & { origin: string }) {
  const { origin, serverId, ownerId, peerId, id } = entry;
  await database.transaction("rw", database.pokes, async () => {
    await database.pokes.put({ ...entry, key: JSON.stringify([origin, serverId, ownerId, peerId, id]) });
    const excess = await range(origin, serverId, ownerId, peerId).count() - perConversation;
    if (excess > 0) await range(origin, serverId, ownerId, peerId).limit(excess).delete();
  });
}

/** Watches a conversation's logged pokes, oldest first. */
export function watchPokes(origin: string, serverId: string, ownerId: string, peerId: string) {
  return liveQuery(() => range(origin, serverId, ownerId, peerId).toArray());
}

/**
 * Removes pokes logged through a server address this device no longer saves. Entries from before
 * addresses were recorded are removed only when `legacyServerId` is set: the caller must know no
 * other connection uses that ID.
 */
export function forgetServerPokes(origin: string, legacyServerId?: string) {
  return database.transaction("rw", database.pokes, async () => {
    await database.pokes.where("origin").equals(origin).delete();
    if (legacyServerId) await database.pokes.where("serverId").equals(legacyServerId).filter((entry) => !entry.origin).delete();
  });
}

export function forgetAllPokes() {
  return database.pokes.clear();
}
