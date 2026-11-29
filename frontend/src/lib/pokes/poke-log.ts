import Dexie, { liveQuery, type Table } from "dexie";

/**
 * A poke sent or received on this device. The server keeps no record of pokes, so this local
 * log is what lets a direct conversation show that someone tried to get your attention.
 */
export interface LoggedPoke {
  /** `serverId/ownerId/peerId/id` */
  key: string;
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
  }
}

const database = new PokeLogDatabase();
/** Older entries are dropped so a busy conversation cannot grow the log without bound. */
const perConversation = 100;

function range(serverId: string, ownerId: string, peerId: string) {
  return database.pokes.where("[serverId+ownerId+peerId+createdAt]")
    .between([serverId, ownerId, peerId, Dexie.minKey], [serverId, ownerId, peerId, Dexie.maxKey]);
}

export async function logPoke(entry: Omit<LoggedPoke, "key">) {
  const { serverId, ownerId, peerId, id } = entry;
  await database.transaction("rw", database.pokes, async () => {
    await database.pokes.put({ ...entry, key: `${serverId}/${ownerId}/${peerId}/${id}` });
    const excess = await range(serverId, ownerId, peerId).count() - perConversation;
    if (excess > 0) await range(serverId, ownerId, peerId).limit(excess).delete();
  });
}

/** Watches a conversation's logged pokes, oldest first. */
export function watchPokes(serverId: string, ownerId: string, peerId: string) {
  return liveQuery(() => range(serverId, ownerId, peerId).toArray());
}

export function forgetServerPokes(serverId: string) {
  return database.pokes.where("serverId").equals(serverId).delete();
}

export function forgetAllPokes() {
  return database.pokes.clear();
}
