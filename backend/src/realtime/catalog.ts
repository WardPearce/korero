import { fail } from "../security/errors";
import type { Channel } from "./types";

/** Every channel by ID, kept in step with the database. */
export class ChannelCatalog extends Map<string, Channel> {
  /** The channel with this ID, or a `NOT_FOUND` error. */
  find(id: string) {
    return this.get(id) ?? fail("NOT_FOUND");
  }

  /** The channel's parent, as it is or as it would be after `reparented` moves. */
  parentOf(channel: Channel, reparented?: Channel) {
    const parentId = channel.id === reparented?.id ? reparented.parentId : channel.parentId;
    return parentId ? this.get(parentId) : undefined;
  }

  hasChildren(id: string) {
    return [...this.values()].some(({ parentId }) => parentId === id);
  }
}

/** Display order: position, then name, then ID. */
export const compareChannels = (a: Channel, b: Channel) =>
  a.position - b.position || a.name.localeCompare(b.name) || a.id.localeCompare(b.id);
