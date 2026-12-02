import { audit } from "../../database";
import type { Account, Session } from "../../modules/auth";
import type { httpBodies } from "../../protocol";
import { fail } from "../../security/errors";
import { customEmojiPage } from "../constants";
import type { Hub } from "../hub";

/** The server's custom emoji and stickers. Changes are audited and announced to everyone. */
export class Emojis {
  constructor(private readonly hub: Hub) {}

  private get store() { return this.hub.customEmojis; }

  upload(session: Session, body: typeof httpBodies.customEmojiUpload.static) {
    const actor = this.hub.authorize(session.accountId, "manageEmojis");
    const emoji = this.hub.db.transaction((tx) => {
      const created = this.store.create(actor.id, body);
      audit(tx, actor.id, "emoji.created", created.id, { kind: created.kind, name: created.name });
      return created;
    }, { behavior: "immediate" });
    this.hub.connections.broadcastAll("emoji.updated", emoji);
    return emoji;
  }

  /** Every emoji and sticker, for clients whose snapshot left the catalog out. */
  catalog() {
    return this.store.list();
  }

  page(after: string | undefined) {
    return this.store.page(after, customEmojiPage);
  }

  image(id: string) {
    return this.store.image(id);
  }

  rename(actor: Account, id: string, name: string) {
    this.hub.permissions.require(actor, "manageEmojis");
    const emoji = this.hub.db.transaction((tx) => {
      const previous = this.store.get(id) ?? fail("NOT_FOUND");
      const renamed = this.store.rename(id, name);
      audit(tx, actor.id, "emoji.renamed", id, { kind: renamed.kind, name: renamed.name, previousName: previous.name });
      return renamed;
    }, { behavior: "immediate" });
    this.hub.connections.broadcastAll("emoji.updated", emoji);
    return emoji;
  }

  delete(actor: Account, id: string) {
    this.hub.permissions.require(actor, "manageEmojis");
    this.hub.db.transaction((tx) => {
      const removed = this.store.remove(id);
      audit(tx, actor.id, "emoji.deleted", id, { kind: removed.kind, name: removed.name });
    }, { behavior: "immediate" });
    this.hub.connections.broadcastAll("emoji.deleted", { id });
  }
}
