import { randomUUID } from "node:crypto";
import { isBanned, type Account, type Session } from "../../modules/auth";
import type { EncryptedFile } from "../../modules/direct-messages";
import { attachmentDataLength, directAttachmentOverhead, type httpBodies } from "../../protocol";
import { fail, ProtocolError, RateLimit } from "../../security/errors";
import { responseByteBudget } from "../constants";
import type { Hub } from "../hub";
import { withinBudget } from "../response";
import type { Peer, RequestPayload } from "../types";

const proofLifetime = 30_000;
const proofLimit = 2048;

/**
 * Direct messages between two accounts. Message bodies are end-to-end encrypted by clients;
 * the server stores and relays them, and delivers queued ones when the recipient comes online.
 */
export class Direct {
  private readonly pokeRate = new RateLimit(6);
  private readonly contactProofRate = new RateLimit(30);
  private readonly contactReplyRate = new RateLimit(120);
  private readonly contactChallenges = new Map<string, { requester: Peer; accountId: string; expiresAt: number }>();

  constructor(private readonly hub: Hub) {}

  private get store() { return this.hub.directMessages; }

  identities(actor: Account, accountId: string) { return this.store.identities(actor.id, accountId); }

  block(actor: Account, { accountId, blocked }: RequestPayload<"direct.block">) {
    if (accountId === actor.id) fail("INVALID_REQUEST");
    this.store.setBlock(actor.id, accountId, blocked);
    this.hub.connections.broadcast(this.hub.activeDevices(actor.id), "state.invalidated", {});
    return {};
  }

  contactChallenge(requester: Peer, actor: Account, { accountId, nonce }: RequestPayload<"direct.contactChallenge">) {
    this.hub.permissions.require(actor, "sendDirectMessages");
    this.contactProofRate.take(actor.id);
    this.store.peer(actor.id, accountId);
    // A blocked pair cannot reach each other's devices this way either; NOT_FOUND matches an offline recipient.
    if (this.store.blocksDelivery(actor.id, accountId)) fail("NOT_FOUND");
    const recipients = this.hub.activeDevices(accountId);
    if (!recipients.length || isBanned(this.hub.db, accountId)) fail("NOT_FOUND");
    const now = Date.now();
    for (const [pendingNonce, pending] of this.contactChallenges) {
      if (pending.expiresAt <= now || pending.requester.closed) this.contactChallenges.delete(pendingNonce);
    }
    if (this.contactChallenges.has(nonce)) fail("CONFLICT");
    if (this.contactChallenges.size >= proofLimit) fail("LIMIT");
    this.contactChallenges.set(nonce, { requester, accountId, expiresAt: now + proofLifetime });
    this.hub.connections.broadcast(recipients, "direct.contactProof", { accountId: actor.id, nonce });
    return {};
  }

  contactProof(actor: Account, { nonce, signature }: RequestPayload<"direct.contactProof">) {
    const challenge = this.contactChallenges.get(nonce);
    if (!challenge || challenge.accountId !== actor.id || challenge.expiresAt <= Date.now() || challenge.requester.closed) {
      fail("NOT_FOUND");
    }
    this.contactReplyRate.take(actor.id);
    // Multiple devices can answer. The requesting client consumes the first valid signature.
    this.hub.connections.event(challenge.requester, "direct.contactProof", { accountId: actor.id, nonce, signature });
    return {};
  }
  inbox(actor: Account) { return this.store.inbox(actor.id); }
  history(actor: Account, { accountId, before }: RequestPayload<"direct.history">) { return this.store.history(actor.id, accountId, before); }
  pending(actor: Account) { return withinBudget(this.store.pending(actor.id), responseByteBudget); }
  acknowledge(actor: Account, ids: string[]) { this.store.acknowledge(actor.id, ids); }

  /** Sends an encrypted packet, with any files the sender encrypted. */
  send(actor: Account, payload: RequestPayload<"direct.send">, files: EncryptedFile[] = []) {
    const { accountId, id } = payload;
    this.authorizeSend(actor, files.length > 0);
    this.store.peer(actor.id, accountId);
    if (isBanned(this.hub.db, accountId)) fail("NOT_FOUND");
    if (this.store.blocksDelivery(actor.id, accountId)) fail("FORBIDDEN");
    const recipients = this.hub.activeDevices(accountId);
    const message = this.store.send(actor.id, payload, recipients.length > 0, files);
    if (message) this.hub.connections.broadcast([...this.hub.activeDevices(actor.id), ...recipients], "direct.created", message);
    return { messageId: id, queued: !recipients.length };
  }

  /** Checks direct attachment permissions before reading the upload. */
  requireUploadAccess(session: Session) {
    const actor = this.hub.sessionPeers(session)[0]?.account ?? fail("NOT_FOUND");
    this.requireSendPermission(actor, true);
  }

  /** Sends a packet with files over HTTP. Each file may exceed the plaintext limit by the encryption overhead. */
  uploadAttachment(session: Session, payload: typeof httpBodies.directAttachmentUpload.static) {
    const { settings } = this.hub;
    const peer = this.hub.sessionPeer(session, payload.connectionId);
    const actor = peer.account!;
    this.requireSendPermission(actor, true);
    const maxBytes = settings.maxAttachmentBytes + directAttachmentOverhead;
    const { files, connectionId: _, ...packet } = payload;
    if (files.some(({ data }) => data.length > attachmentDataLength(maxBytes))) settings.attachmentTooLarge();
    return this.send(actor, packet, files.map(({ data: encoded }) => {
      const data = Buffer.from(encoded, "base64");
      if (data.length > maxBytes) settings.attachmentTooLarge();
      if (data.length <= directAttachmentOverhead || data.toString("base64") !== encoded) fail("INVALID_REQUEST");
      return { size: data.length, data };
    }));
  }

  /** An encrypted file of a direct message, for its sender or recipient. */
  downloadAttachment(session: Session, connectionId: string, messageId: string, index = 0) {
    this.hub.sessionPeer(session, connectionId);
    const size = this.store.attachmentSize(session.accountId, messageId, index);
    this.hub.attachmentDownloadRate.take(session.accountId, size);
    return { data: this.store.attachmentData(messageId, index).toString("base64") };
  }

  edit(actor: Account, payload: RequestPayload<"direct.edit">) {
    this.authorizeSend(actor);
    if (this.store.blocksDelivery(actor.id, payload.accountId)) fail("FORBIDDEN");
    const recipients = this.hub.activeDevices(payload.accountId);
    const message = this.store.edit(actor.id, payload, recipients.length > 0);
    this.hub.connections.broadcast([...this.hub.activeDevices(actor.id), ...recipients], "direct.edited", message);
    return {};
  }

  delete(actor: Account, { accountId, id }: RequestPayload<"direct.delete">) {
    this.authorizeSend(actor);
    const recipients = this.hub.activeDevices(accountId);
    this.store.delete(actor.id, accountId, id, recipients.length > 0);
    this.hub.connections.broadcast([...this.hub.activeDevices(actor.id), ...recipients], "direct.deleted",
      { id, senderId: actor.id, recipientId: accountId });
    return {};
  }

  /** A short nudge to someone online. Not stored. */
  poke(actor: Account, { accountId, message }: RequestPayload<"direct.poke">) {
    this.hub.permissions.require(actor, "sendDirectMessages");
    if (actor.id === accountId) fail("INVALID_REQUEST");
    if (this.store.blocksDelivery(actor.id, accountId)) fail("FORBIDDEN");
    const recipients = this.hub.activeDevices(accountId);
    if (!recipients.length || isBanned(this.hub.db, accountId)) {
      throw new ProtocolError("CONFLICT", "The recipient is offline.");
    }
    // An undeliverable poke does not spend the sender's allowance.
    try {
      this.pokeRate.take(actor.id);
    } catch (error) {
      if (!(error instanceof ProtocolError) || error.code !== "RATE_LIMITED") throw error;
      // Clients read the wait from this message to hold off sending until it passes.
      const seconds = Math.max(1, Math.ceil(this.pokeRate.retryAfterMs(actor.id) / 1000));
      throw new ProtocolError("RATE_LIMITED", `You're poking too fast. Try again in ${seconds} ${seconds === 1 ? "second" : "seconds"}.`);
    }
    this.hub.connections.broadcast(recipients, "direct.poked", {
      id: randomUUID(), senderId: actor.id, senderName: actor.displayName, recipientId: accountId,
      message: message?.trim() || undefined,
    });
    return {};
  }

  private requireSendPermission(actor: Account, withFiles: boolean) {
    this.hub.permissions.require(actor, "sendDirectMessages");
    if (withFiles) this.hub.permissions.require(actor, "attachFiles");
  }

  private authorizeSend(actor: Account, withFiles = false) {
    this.requireSendPermission(actor, withFiles);
    this.hub.messageRate.take(actor.id);
  }
}
