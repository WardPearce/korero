import { sql } from "drizzle-orm";
import { type AnySQLiteColumn, blob, check, index, integer, primaryKey, sqliteTable, text, uniqueIndex } from "drizzle-orm/sqlite-core";

export const metadata = sqliteTable("metadata", { key: text().primaryKey(), value: text().notNull() });
export const settings = sqliteTable("settings", { key: text().primaryKey(), value: text().notNull() });
export const storedMessageUsage = sqliteTable("stored_message_usage", {
  id: integer().primaryKey(), bytes: integer().notNull(),
}, (table) => [check("stored_message_usage_singleton", sql`${table.id} = 1`)]);
export const rolesTable = sqliteTable("roles", { id: text().primaryKey(), name: text().notNull(), rank: integer().notNull().unique(),
  mentionable: integer({ mode: "boolean" }).notNull().default(false),
  /** Clients leave the role out of member badges and show the next held role instead. */
  badgeHidden: integer("badge_hidden", { mode: "boolean" }).notNull().default(false),
  /** Members holding the role may speak where a channel's needed talk power is at most this. */
  talkPower: integer("talk_power").notNull().default(0) },
  // Role names are unique regardless of case.
  (table) => [uniqueIndex("roles_name_unique").on(sql`lower(${table.name})`)]);
export const permissionsTable = sqliteTable("permissions", { name: text().primaryKey() });
export const rolePermissions = sqliteTable("role_permissions", {
  role: text().notNull().references(() => rolesTable.id),
  permission: text().notNull().references(() => permissionsTable.name),
}, (table) => [primaryKey({ columns: [table.role, table.permission] })]);
export const accounts = sqliteTable("accounts", {
  id: text().primaryKey(), displayName: text("display_name").notNull(), createdAt: integer("created_at").notNull(),
  badge: text(),
  /**
   * Set when a banned account deleted itself. Only the row, its identity and its ban remain, so the identity stays
   * banned; the row goes once the ban ends.
   */
  deletedAt: integer("deleted_at"),
});
export const profilePictures = sqliteTable("profile_pictures", {
  accountId: text("account_id").primaryKey().references(() => accounts.id, { onDelete: "cascade" }),
  revision: text().notNull(),
  data: blob({ mode: "buffer" }).notNull(),
});
export const hostedAccounts = sqliteTable("hosted_accounts", {
  username: text().primaryKey().notNull(),
  credentialDigest: text("credential_digest").notNull(),
  encryptedData: text("encrypted_data").notNull(),
  revision: integer().notNull(),
  recoveryDigest: text("recovery_digest"),
  wrappedKey: text("wrapped_key"),
});
export const hostedAccountUsage = sqliteTable("hosted_account_usage", {
  id: integer().primaryKey(), bytes: integer().notNull(),
}, (table) => [check("hosted_account_usage_singleton", sql`${table.id} = 1`)]);
export const accountRoles = sqliteTable("account_roles", {
  accountId: text("account_id").notNull().references(() => accounts.id, { onDelete: "cascade" }),
  role: text().notNull().references(() => rolesTable.id),
}, (table) => [primaryKey({ columns: [table.accountId, table.role] }), index("account_roles_role").on(table.role)]);
export const accountIdentities = sqliteTable("account_identities", {
  accountId: text("account_id").primaryKey().references(() => accounts.id, { onDelete: "cascade" }),
  publicKey: text("public_key").unique().notNull(),
  origin: text().notNull(),
  joinedViaInvitation: integer("joined_via_invitation", { mode: "boolean" }).notNull().default(false),
});
export const sessions = sqliteTable("sessions", {
  id: text().primaryKey(), accountId: text("account_id").notNull().references(() => accounts.id, { onDelete: "cascade" }),
  deviceName: text("device_name").notNull(), createdAt: integer("created_at").notNull(), lastActive: integer("last_active").notNull(),
  expiresAt: integer("expires_at").notNull(), accessDigest: text("access_digest").unique().notNull(), accessExpires: integer("access_expires").notNull(),
  refreshDigest: text("refresh_digest").unique().notNull(), revokedAt: integer("revoked_at"),
}, (table) => [index("sessions_account").on(table.accountId, table.revokedAt), index("sessions_expiry").on(table.expiresAt)]);
export const refreshHistory = sqliteTable("refresh_history", {
  digest: text().primaryKey(), sessionId: text("session_id").notNull().references(() => sessions.id, { onDelete: "cascade" }),
  replacedAt: integer("replaced_at").notNull(), successorDigest: text("successor_digest").notNull(),
}, (table) => [index("refresh_history_session").on(table.sessionId)]);
export const invitations = sqliteTable("invitations", {
  id: text().primaryKey(), digest: text().unique().notNull(), createdBy: text("created_by").notNull().references(() => accounts.id),
  expiresAt: integer("expires_at"), usesLeft: integer("uses_left"), revokedAt: integer("revoked_at"),
  adminOnly: integer("admin_only", { mode: "boolean" }).notNull().default(false),
});
/** One row per account that registered through an invitation. */
export const invitationRedemptions = sqliteTable("invitation_redemptions", {
  accountId: text("account_id").primaryKey().references(() => accounts.id, { onDelete: "cascade" }),
  invitationId: text("invitation_id").notNull().references(() => invitations.id),
  redeemedAt: integer("redeemed_at").notNull(),
}, (table) => [index("invitation_redemptions_invitation").on(table.invitationId, table.redeemedAt)]);
export const setup = sqliteTable("setup", {
  id: integer().primaryKey(), digest: text().notNull(), expiresAt: integer("expires_at").notNull(),
}, (table) => [check("setup_singleton", sql`${table.id} = 1`)]);
export const channels = sqliteTable("channels", {
  id: text().primaryKey(), parentId: text("parent_id").references((): AnySQLiteColumn => channels.id),
  name: text().notNull(), description: text().notNull().default(""), position: integer().notNull().default(0), capacity: integer(),
  temporary: integer({ mode: "boolean" }).notNull().default(false), passwordHash: text("password_hash"),
  backgroundImageUrl: text("background_image_url"), icon: text(),
  audioBitrate: integer("audio_bitrate"),
  /** The talk power a member needs to speak here; 0 lets anyone with `speak` talk. */
  neededTalkPower: integer("needed_talk_power").notNull().default(0),
  /** Voice, screen and camera media here are end-to-end encrypted. Fixed at creation. */
  e2ee: integer({ mode: "boolean" }).notNull().default(false),
}, (table) => [index("channels_parent").on(table.parentId, table.position)]);
/**
 * The channel password each account last entered, as the channel's hash at the time. A matching hash means the
 * account need not enter it again, and may move others into the channel. Changing the password invalidates it.
 */
export const channelPasswordEntries = sqliteTable("channel_password_entries", {
  accountId: text("account_id").notNull().references(() => accounts.id, { onDelete: "cascade" }),
  channelId: text("channel_id").notNull().references(() => channels.id, { onDelete: "cascade" }),
  passwordHash: text("password_hash").notNull(),
}, (table) => [primaryKey({ columns: [table.accountId, table.channelId] }), index("channel_password_entries_channel").on(table.channelId)]);
export const channelOverrides = sqliteTable("channel_overrides", {
  channelId: text("channel_id").notNull().references(() => channels.id, { onDelete: "cascade" }),
  role: text().notNull().references(() => rolesTable.id), permission: text().notNull().references(() => permissionsTable.name),
  allow: integer({ mode: "boolean" }).notNull(),
}, (table) => [primaryKey({ columns: [table.channelId, table.role, table.permission] }), check("override_allow", sql`${table.allow} IN (0,1)`)]);
export const bans = sqliteTable("bans", {
  accountId: text("account_id").primaryKey().references(() => accounts.id, { onDelete: "cascade" }),
  /** Null once the account that issued the ban is deleted. */
  actorId: text("actor_id").references(() => accounts.id, { onDelete: "set null" }), expiresAt: integer("expires_at"),
});
export const messages = sqliteTable("messages", {
  id: text().primaryKey(), channelId: text("channel_id").references(() => channels.id, { onDelete: "cascade" }),
  senderId: text("sender_id").notNull().references(() => accounts.id), recipientId: text("recipient_id").references(() => accounts.id),
  text: text().notNull(), html: text(), createdAt: integer("created_at").notNull(), editedAt: integer("edited_at"), pinnedAt: integer("pinned_at"),
  // Not a foreign key: replies outlive the message they answer.
  replyToId: text("reply_to_id"),
  /** A custom sticker's ID. Not a foreign key: deleting a sticker keeps old messages. */
  stickerId: text("sticker_id"),
}, (table) => [
  check("message_destination", sql`(${table.channelId} IS NULL) != (${table.recipientId} IS NULL)`),
  index("messages_channel").on(table.channelId, table.createdAt, table.id),
  index("messages_pins").on(table.channelId, table.pinnedAt, table.id).where(sql`${table.pinnedAt} IS NOT NULL`),
  index("messages_direct").on(table.senderId, table.recipientId, table.createdAt, table.id),
  index("messages_retention").on(table.createdAt),
]);
export const attachments = sqliteTable("attachments", {
  messageId: text("message_id").notNull().references(() => messages.id, { onDelete: "cascade" }),
  /** The file's place in its message, from 0. */
  position: integer().notNull().default(0),
  name: text().notNull(),
  size: integer().notNull(),
  data: blob({ mode: "buffer" }).notNull(),
}, (table) => [primaryKey({ columns: [table.messageId, table.position] })]);
export const messageReactions = sqliteTable("message_reactions", {
  messageId: text("message_id").notNull().references(() => messages.id, { onDelete: "cascade" }),
  emoji: text().notNull(),
  accountId: text("account_id").notNull().references(() => accounts.id, { onDelete: "cascade" }),
  createdAt: integer("created_at").notNull(),
}, (table) => [primaryKey({ columns: [table.messageId, table.emoji, table.accountId] })]);
export const messageMentions = sqliteTable("message_mentions", {
  messageId: text("message_id").notNull().references(() => messages.id, { onDelete: "cascade" }),
  kind: text({ enum: ["account", "role"] }).notNull(),
  target: text().notNull(),
}, (table) => [primaryKey({ columns: [table.messageId, table.kind, table.target] })]);
export const directBlocks = sqliteTable("direct_blocks", {
  ownerId: text("owner_id").notNull().references(() => accounts.id, { onDelete: "cascade" }),
  blockedId: text("blocked_id").notNull().references(() => accounts.id, { onDelete: "cascade" }),
}, (table) => [primaryKey({ columns: [table.ownerId, table.blockedId] }),
  check("direct_block_participants", sql`${table.ownerId} != ${table.blockedId}`)]);

export const directMessages = sqliteTable("direct_messages", {
  id: text().primaryKey(),
  senderId: text("sender_id").notNull().references(() => accounts.id),
  recipientId: text("recipient_id").notNull().references(() => accounts.id),
  createdAt: integer("created_at").notNull(),
  // Set when the sender replaces the ciphertext.
  editedAt: integer("edited_at"),
  // Null until a recipient device acknowledges the packet.
  deliveredAt: integer("delivered_at"),
  nonce: text().notNull(),
  ciphertext: text().notNull(),
  signature: text().notNull(),
}, (table) => [
  check("direct_message_participants", sql`${table.senderId} != ${table.recipientId}`),
  index("direct_messages_sender").on(table.senderId, table.recipientId, table.createdAt, table.id),
  index("direct_messages_recipient").on(table.recipientId, table.createdAt),
  index("direct_messages_pending").on(table.recipientId, table.deliveredAt, table.createdAt),
  index("direct_messages_retention").on(table.createdAt),
  index("direct_messages_delivered").on(table.deliveredAt).where(sql`${table.deliveredAt} IS NOT NULL`),
]);
/**
 * Encrypted files sent with a direct message. Only the sender and recipient hold the keys, which travel inside the
 * message ciphertext. Rows outlive a delivered packet when the server does not persist messages, so they are not tied
 * to `direct_messages` and are removed with the message or at the direct message cutoff.
 */
export const directAttachments = sqliteTable("direct_attachments", {
  messageId: text("message_id").notNull(),
  /** The file's place in its message, from 0. */
  position: integer().notNull(),
  senderId: text("sender_id").notNull().references(() => accounts.id),
  recipientId: text("recipient_id").notNull().references(() => accounts.id),
  createdAt: integer("created_at").notNull(),
  size: integer().notNull(),
  data: blob({ mode: "buffer" }).notNull(),
}, (table) => [
  primaryKey({ columns: [table.messageId, table.position] }),
  index("direct_attachments_sender").on(table.senderId),
  index("direct_attachments_retention").on(table.createdAt),
]);
export const auditEvents = sqliteTable("audit", {
  id: integer().primaryKey(), actorId: text("actor_id").references(() => accounts.id), action: text().notNull(),
  targetId: text("target_id"), createdAt: integer("created_at").notNull(),
  details: text({ mode: "json" }).$type<Record<string, string | number | boolean | string[] | null>>(),
}, (table) => [index("audit_actor").on(table.actorId, table.id), index("audit_age").on(table.createdAt)]);
export const speakingRestrictions = sqliteTable("speaking_restrictions", {
  accountId: text("account_id").primaryKey().references(() => accounts.id, { onDelete: "cascade" }),
  /** Null once the account that applied the restriction is deleted. */
  actorId: text("actor_id").references(() => accounts.id, { onDelete: "set null" }),
});
export const hearingRestrictions = sqliteTable("hearing_restrictions", {
  accountId: text("account_id").primaryKey().references(() => accounts.id, { onDelete: "cascade" }),
  /** Null once the account that applied the restriction is deleted. */
  actorId: text("actor_id").references(() => accounts.id, { onDelete: "set null" }),
});
export const customEmojis = sqliteTable("custom_emojis", {
  id: text().primaryKey(),
  kind: text({ enum: ["emoji", "sticker"] }).notNull(),
  name: text().notNull(),
  mime: text().notNull(),
  size: integer().notNull(),
  width: integer().notNull(),
  height: integer().notNull(),
  animated: integer({ mode: "boolean" }).notNull(),
  data: blob({ mode: "buffer" }).notNull(),
  createdBy: text("created_by").references(() => accounts.id, { onDelete: "set null" }),
  createdAt: integer("created_at").notNull(),
}, (table) => [uniqueIndex("custom_emojis_name").on(table.kind, table.name)]);
