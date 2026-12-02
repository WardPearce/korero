import { editableBuiltInRoleIds, memberPermissions, type Permission, type Role } from "../database";
import type { VideoSource } from "../modules/media";
import { bytesPerMiB, type Request } from "../protocol";

/** Characters of a message kept in reply previews and mention notifications. */
export const replyPreviewLength = 120;

/** Requests that only a person acting sends, so they restart the AFK timer. Background sync and media setup do not. */
export const activeRequests = new Set<Request["type"]>(["presence.set", "channel.join", "channel.leave", "channel.view", "chat.typing",
  "message.send", "message.edit", "message.delete", "message.react", "message.pin", "message.search",
  "direct.send", "direct.edit", "direct.delete", "direct.poke",
  "activity.create", "activity.join", "activity.spectate", "activity.ready", "activity.start", "activity.action", "activity.rematch"]);

/** Catalog items per `emoji.list` page, and the largest catalog sent inside a snapshot. */
export const customEmojiPage = 500;
/** Different emoji one message may collect as reactions. */
export const maxReactionEmoji = 20;

/** Recent replies kept per connection for retried requests. */
export const replyWindow = 16;
export const replayByteLimit = 262144;

export const probeIntervalSeconds = 10;
export const probeTimeoutMs = 20_000;
/** Unauthenticated connections must authenticate within this time. */
export const authenticationTimeoutMs = 5000;

/** Memory for files in live (unstored) messages, server-wide and per account. */
export const liveAttachmentLimit = 32 * bytesPerMiB;
export const liveAttachmentLimitPerAccount = 8 * bytesPerMiB;

/** How long a kicked account must wait before reconnecting. */
export const kickSeconds = 60;

/** Grants a role may hold and still be given to new accounts. */
export const registrationGrants = new Set<Permission>(memberPermissions);
/** Built-in roles whose grants administrators may change. */
export const configurableRoles = new Set<Role>(editableBuiltInRoleIds);
export const videoPermissions = { screen: "shareScreen", camera: "useCamera" } satisfies Record<VideoSource, Permission>;

/** Channel passwords use the same hashing as account passwords. */
export const channelPasswordOptions = { algorithm: "argon2id", memoryCost: 19456, timeCost: 2 } as const;

/** Leaves room for the response envelope within the desktop client's 256 KiB frame limit. */
export const responseByteBudget = 240 * 1024;
