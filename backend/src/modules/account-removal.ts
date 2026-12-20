import { and, eq, inArray, isNotNull, or } from "drizzle-orm";
import type { Queries } from "../database";
import {
  accountRoles, accounts, auditEvents, bans, channelPasswordEntries, customEmojis, directAttachments, directBlocks, directMessages,
  hearingRestrictions, invitationRedemptions, invitations, messageReactions, messages, profilePictures, sessions, speakingRestrictions,
} from "../database/schema";
import { isBanned } from "./auth/accounts";

/** The name a deleted, still banned account shows in moderation listings. */
export const deletedAccountName = "Deleted account";

/**
 * Deletes the channel messages and server-held direct messages an account sent. Their files, reactions, mentions,
 * search index entries and storage usage follow through cascades and triggers.
 */
export function deleteSentMessages(db: Queries, accountId: string) {
  db.delete(messages).where(eq(messages.senderId, accountId)).run();
  db.delete(directAttachments).where(eq(directAttachments.senderId, accountId)).run();
  db.delete(directMessages).where(eq(directMessages.senderId, accountId)).run();
}

/** Messages to and from the account, its invitations and who redeemed them, and its name on audit events. */
function deleteReferences(db: Queries, accountId: string) {
  deleteSentMessages(db, accountId);
  db.delete(messages).where(eq(messages.recipientId, accountId)).run();
  db.delete(directAttachments).where(eq(directAttachments.recipientId, accountId)).run();
  db.delete(directMessages).where(eq(directMessages.recipientId, accountId)).run();
  const created = db.select({ id: invitations.id }).from(invitations).where(eq(invitations.createdBy, accountId));
  db.delete(invitationRedemptions).where(inArray(invitationRedemptions.invitationId, created)).run();
  db.delete(invitations).where(eq(invitations.createdBy, accountId)).run();
  db.update(auditEvents).set({ actorId: null }).where(eq(auditEvents.actorId, accountId)).run();
}

/**
 * Deletes an account and everything that refers to it. Sessions, roles, the identity and other per-account rows cascade.
 * Bans and server mutes it applied stay in force without an actor.
 */
export function deleteAccountData(db: Queries, accountId: string) {
  deleteReferences(db, accountId);
  db.delete(accounts).where(eq(accounts.id, accountId)).run();
}

/**
 * Deletes everything about a banned account except the fact that its identity is banned: the account row, renamed,
 * with its identity and ban. `removeReleasedAccounts` deletes the rest once the ban ends.
 */
export function deleteBannedAccountData(db: Queries, accountId: string) {
  deleteReferences(db, accountId);
  for (const table of [profilePictures, accountRoles, sessions, channelPasswordEntries, messageReactions, invitationRedemptions,
    speakingRestrictions, hearingRestrictions]) {
    db.delete(table).where(eq(table.accountId, accountId)).run();
  }
  db.delete(directBlocks).where(or(eq(directBlocks.ownerId, accountId), eq(directBlocks.blockedId, accountId))).run();
  db.update(customEmojis).set({ createdBy: null }).where(eq(customEmojis.createdBy, accountId)).run();
  db.update(bans).set({ actorId: null }).where(eq(bans.actorId, accountId)).run();
  db.update(speakingRestrictions).set({ actorId: null }).where(eq(speakingRestrictions.actorId, accountId)).run();
  db.update(hearingRestrictions).set({ actorId: null }).where(eq(hearingRestrictions.actorId, accountId)).run();
  db.update(accounts).set({ displayName: deletedAccountName, badge: null, deletedAt: Date.now() }).where(eq(accounts.id, accountId)).run();
}

/** Removes deleted accounts whose ban has ended or been lifted, so their identities can register again. Returns their IDs. */
export function removeReleasedAccounts(db: Queries, accountIds?: readonly string[]) {
  const deleted = db.select({ id: accounts.id }).from(accounts)
    .where(and(isNotNull(accounts.deletedAt), accountIds ? inArray(accounts.id, [...accountIds]) : undefined)).all();
  const released = deleted.map(({ id }) => id).filter((id) => !isBanned(db, id));
  for (const id of released) deleteAccountData(db, id);
  return released;
}
