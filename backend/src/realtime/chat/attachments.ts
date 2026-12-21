import { and, eq, gte } from "drizzle-orm";
import type { Session } from "../../modules/auth";
import { attachments, messages } from "../../database/schema";
import { attachmentDataLength, type httpBodies } from "../../protocol";
import { fail } from "../../security/errors";
import type { Hub } from "../hub";
import type { ChatMessages } from "./messages";
import type { StoredMessages } from "./payloads";

/** Message files, which travel over HTTP rather than the WebSocket because of their size. */
export class ChatAttachments {
  constructor(private readonly hub: Hub, private readonly messages: ChatMessages, private readonly stored: StoredMessages) {}

  /** The largest file one attachment may be, as set by administrators. */
  get maxBytes() { return this.hub.settings.maxAttachmentBytes; }

  tooLarge(): never { return this.hub.settings.attachmentTooLarge(); }

  /** Checks that this session can upload somewhere before reading its choice of connection and channel. */
  requireUploadAccess(session: Session) {
    const { hub } = this;
    const peers = hub.sessionPeers(session);
    const account = peers[0]?.account ?? fail("NOT_FOUND");
    for (const channel of hub.catalog.values()) {
      if (hub.permissions.allowed(account, "attachFiles", channel) && peers.some((peer) => hub.canChat(peer, channel))) return;
    }
    fail("FORBIDDEN");
  }

  /** Sends a message with files, on behalf of one of the session's connections. */
  upload(session: Session, payload: typeof httpBodies.attachmentUpload.static) {
    const peer = this.hub.sessionPeer(session, payload.connectionId);
    const channel = this.hub.textChannel(peer, payload.channelId);
    this.hub.permissions.require(peer.account!, "attachFiles", channel);
    const maxBytes = this.maxBytes;
    const { files, ...message } = payload;
    if (files.some(({ data }) => data.length > attachmentDataLength(maxBytes))) this.tooLarge();
    return this.messages.send(peer, message, files.map(({ name, data: encoded }) => {
      const data = Buffer.from(encoded, "base64");
      if (data.length > maxBytes) this.tooLarge();
      if (!data.length || data.toString("base64") !== encoded || !name.trim()) fail("INVALID_REQUEST");
      return { name, size: data.length, data };
    }));
  }

  /** One file of a message the connection may read, base64 encoded. */
  download(session: Session, connectionId: string, messageId: string, index = 0) {
    const { hub } = this;
    const peer = this.hub.sessionPeer(session, connectionId);
    const readable = (channelId: string | null) => {
      const channel = channelId ? hub.catalog.get(channelId) : undefined;
      return !!channel && hub.canChat(peer, channel);
    };
    const live = hub.liveAttachments.get(messageId);
    if (live && readable(live.message.channelId)) {
      const file = live.files[index];
      if (!file) fail("NOT_FOUND");
      hub.attachmentDownloadRate.take(session.accountId, file.size);
      return { data: file.data.toString("base64") };
    }
    if (!hub.config.messaging.persistence) fail("NOT_FOUND");
    const stored = hub.db.select({ size: attachments.size, channelId: messages.channelId }).from(attachments)
      .innerJoin(messages, eq(messages.id, attachments.messageId))
      .where(and(eq(messages.id, messageId), eq(attachments.position, index), gte(messages.createdAt, this.stored.cutoff())))
      .get();
    if (!stored || !readable(stored.channelId)) fail("NOT_FOUND");
    hub.attachmentDownloadRate.take(session.accountId, stored.size);
    const { data } = hub.db.select({ data: attachments.data }).from(attachments)
      .where(and(eq(attachments.messageId, messageId), eq(attachments.position, index))).get()!;
    return { data: data.toString("base64") };
  }
}
