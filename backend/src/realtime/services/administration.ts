import { and, count, desc, eq, like, lt, sql } from "drizzle-orm";
import { alias } from "drizzle-orm/sqlite-core";
import { audit, DEFAULT_ROLE_KEY } from "../../database";
import { accounts, auditEvents, channels, hostedAccounts, hostedAccountUsage, rolesTable, storedMessageUsage } from "../../database/schema";
import type { Account } from "../../modules/auth";
import { attachmentUsage } from "../../modules/message-storage";
import { maxAfkTimeoutMinutes, type httpBodies } from "../../protocol";
import { fail } from "../../security/errors";
import { sanitizeChatHtml } from "../../security/html";
import type { Hub } from "../hub";
import { saveSetting } from "../settings";
import type { Peer } from "../types";

const auditActor = alias(accounts, "audit_actor_account");
const auditTarget = alias(accounts, "audit_target_account");

type AuditFilters = { before?: number | string; actorId?: string; prefix?: string };

/** Server-wide preferences, the banner and name, and the audit log and metrics administrators read. */
export class Administration {
  constructor(private readonly hub: Hub) {}

  private get settings() { return this.hub.settings; }

  preferences(accountId: string) {
    const { hub, settings } = this;
    const actor = hub.authorize(accountId, "manageSettings");
    const canSetDefaultRole = hub.permissions.allowed(actor, "manageRoles");
    return { motd: settings.motd, motdHtml: settings.motdHtml, defaultRole: settings.defaultRole, canSetDefaultRole,
      defaultRoles: canSetDefaultRole ? hub.permissions.registrationRoles().filter((role) => hub.permissions.canManageRole(actor, role)) : [],
      defaultAudioBitrate: settings.defaultAudioBitrate, configuredAudioBitrate: hub.config.media.target_audio_bitrate,
      audioBitrateLocked: settings.audioBitrateLocked,
      maxAttachmentMiB: settings.maxAttachmentMiB, maxSupportedAttachmentMiB: settings.maxSupportedAttachmentMiB,
      afkTimeoutMinutes: settings.afkTimeoutMinutes, maxAfkTimeoutMinutes };
  }

  /** Omitted fields keep their current value. Each change is audited. */
  savePreferences(accountId: string, changes: typeof httpBodies.serverPreferences.static) {
    const { hub, settings } = this;
    const actor = hub.authorize(accountId, "manageSettings");
    const motd = changes.motd?.trim() ?? settings.motd;
    // New text without markup is plain, so formatting from the previous message is dropped.
    const motdHtml = !motd ? "" : changes.motdHtml !== undefined ? sanitizeChatHtml(changes.motdHtml) ?? ""
      : changes.motd !== undefined && motd !== settings.motd ? "" : settings.motdHtml;
    const defaultRole = changes.defaultRole?.trim() ?? settings.defaultRole;
    const bitrate = changes.defaultAudioBitrate === undefined ? settings.defaultAudioBitrate : changes.defaultAudioBitrate;
    const attachmentMiB = changes.maxAttachmentMiB ?? settings.maxAttachmentMiB;
    const afkTimeoutMinutes = changes.afkTimeoutMinutes ?? settings.afkTimeoutMinutes;
    if (defaultRole !== settings.defaultRole) {
      hub.permissions.require(actor, "manageRoles");
      if (!hub.permissions.registrationRoles().includes(defaultRole) || !hub.permissions.canManageRole(actor, defaultRole)) fail("FORBIDDEN");
    }
    if (bitrate !== settings.defaultAudioBitrate && settings.audioBitrateLocked) fail("FORBIDDEN");
    if (attachmentMiB !== settings.maxAttachmentMiB && attachmentMiB > settings.maxSupportedAttachmentMiB) fail("INVALID_REQUEST");
    hub.db.transaction((tx) => {
      if (motdHtml !== settings.motdHtml) saveSetting(tx, "motdHtml", motdHtml || null);
      if (motd !== settings.motd || motdHtml !== settings.motdHtml) {
        saveSetting(tx, "motd", motd);
        audit(tx, actor.id, "server.motd_changed", null, { enabled: Boolean(motd) });
      }
      if (defaultRole !== settings.defaultRole) {
        saveSetting(tx, DEFAULT_ROLE_KEY, defaultRole);
        audit(tx, actor.id, "server.default_role_changed", null, { previousRole: settings.defaultRole, role: defaultRole,
          previousRoleName: hub.permissions.nameOf(settings.defaultRole) ?? null, roleName: hub.permissions.nameOf(defaultRole) ?? null });
      }
      if (bitrate !== settings.defaultAudioBitrate) {
        saveSetting(tx, "defaultAudioBitrate", bitrate === null ? null : String(bitrate));
        audit(tx, actor.id, "server.voice_quality_changed", null, { previousBitrate: settings.defaultAudioBitrate, bitrate });
      }
      if (attachmentMiB !== settings.maxAttachmentMiB) {
        saveSetting(tx, "maxAttachmentMiB", String(attachmentMiB));
        audit(tx, actor.id, "server.attachment_limit_changed", null, {
          previousMaxAttachmentMiB: settings.maxAttachmentMiB, maxAttachmentMiB: attachmentMiB,
        });
      }
      if (afkTimeoutMinutes !== settings.afkTimeoutMinutes) {
        saveSetting(tx, "afkTimeoutMinutes", String(afkTimeoutMinutes));
        audit(tx, actor.id, "server.afk_timeout_changed", null, {
          previousAfkTimeoutMinutes: settings.afkTimeoutMinutes, afkTimeoutMinutes,
        });
      }
    }, { behavior: "immediate" });
    const updateSnapshot = motd !== settings.motd || motdHtml !== settings.motdHtml || bitrate !== settings.defaultAudioBitrate ||
      attachmentMiB !== settings.maxAttachmentMiB;
    settings.motd = motd;
    settings.motdHtml = motdHtml;
    settings.defaultRole = defaultRole;
    settings.defaultAudioBitrate = bitrate;
    settings.maxAttachmentMiB = attachmentMiB;
    if (afkTimeoutMinutes !== settings.afkTimeoutMinutes) {
      // A new timeout counts from now, so lowering it does not sweep everyone into AFK at once.
      const now = Date.now();
      for (const connection of hub.connections.connected.values()) connection.lastActiveAt = now;
      settings.afkTimeoutMinutes = afkTimeoutMinutes;
    }
    if (updateSnapshot) hub.connections.invalidateAll();
    return this.preferences(accountId);
  }

  setBanner(accountId: string, url: string | null) {
    const actor = this.hub.authorize(accountId, "manageSettings");
    const bannerImageUrl = url === null ? null : this.settings.imageUrl(url);
    this.hub.db.transaction((tx) => {
      saveSetting(tx, "bannerImageUrl", bannerImageUrl);
      audit(tx, actor.id, "server.banner_changed", null);
    }, { behavior: "immediate" });
    this.settings.banner = bannerImageUrl;
    this.hub.connections.invalidateAll();
    return { bannerImageUrl };
  }

  /** Renames the server, unless the environment fixes its name. */
  rename(actor: Account, name: string | undefined) {
    const { hub } = this;
    hub.permissions.require(actor, "manageSettings");
    const trimmed = name?.trim();
    if (trimmed !== undefined && process.env.VOICE_SERVER_NAME !== undefined) fail("FORBIDDEN");
    hub.db.transaction((tx) => {
      if (trimmed !== undefined) saveSetting(tx, "name", trimmed);
      audit(tx, actor.id, "server.settings_changed", null);
    }, { behavior: "immediate" });
    if (trimmed !== undefined) hub.config.server.name = trimmed;
    hub.connections.broadcastAll("server.changed", { name: hub.config.server.name, registration: hub.config.server.registration });
  }

  /** A page of 100 audit events, newest first, with the names of who and what they concern. */
  audit(accountId: string, { before, actorId, prefix }: AuditFilters) {
    this.hub.authorize(accountId, "viewAdmin");
    const rows = this.hub.db.select({ event: auditEvents, actorName: auditActor.displayName,
      targetAccountName: auditTarget.displayName, targetChannelName: channels.name, targetRoleName: rolesTable.name })
      .from(auditEvents)
      .leftJoin(auditActor, eq(auditEvents.actorId, auditActor.id))
      .leftJoin(auditTarget, eq(auditEvents.targetId, auditTarget.id))
      .leftJoin(channels, eq(auditEvents.targetId, channels.id))
      .leftJoin(rolesTable, eq(auditEvents.targetId, rolesTable.id))
      .where(and(before === undefined ? undefined : lt(auditEvents.id, Number(before)),
        actorId ? eq(auditEvents.actorId, actorId) : undefined,
        prefix ? like(auditEvents.action, prefix + ".%") : undefined))
      .orderBy(desc(auditEvents.id)).limit(101).all();
    const events = rows.slice(0, 100).map(({ event, actorName, targetAccountName, targetChannelName, targetRoleName }) =>
      ({ ...event, actorName, targetName: targetAccountName ?? targetChannelName ?? targetRoleName }));
    return { events, next: rows.length > 100 ? events.at(-1)!.id : null };
  }

  /** The older WebSocket form of the audit log: bare events, 100 at a time. */
  recentAudit(actor: Account, before?: number) {
    this.hub.permissions.require(actor, "viewAdmin");
    return this.hub.db.select({ id: auditEvents.id, actorId: auditEvents.actorId, action: auditEvents.action,
      targetId: auditEvents.targetId, createdAt: auditEvents.createdAt }).from(auditEvents)
      .where(before ? lt(auditEvents.id, before) : undefined)
      .orderBy(desc(auditEvents.id)).limit(100).all();
  }

  /** Connection counts, bandwidth and storage use. */
  async metrics(accountId: string) {
    const { hub } = this;
    hub.authorize(accountId, "viewAdmin");
    const bandwidth = await hub.media.bandwidth();
    hub.authorize(accountId, "viewAdmin");
    const { db, config } = hub;
    const { limits, messaging, server } = config;
    const bytes = (value: unknown) => Number(value ?? 0);
    const messageBytes = db.select({ bytes: storedMessageUsage.bytes }).from(storedMessageUsage).get()?.bytes ?? 0;
    const attachmentBytes = attachmentUsage(db, "").total;
    const hostedBytes = db.select({ bytes: hostedAccountUsage.bytes }).from(hostedAccountUsage).get()?.bytes ?? 0;
    const hosted = db.select({ total: count() }).from(hostedAccounts).get()?.total ?? 0;
    const [[databaseBytes] = []] = db.values<[number]>(sql`select page_count * page_size from pragma_page_count(), pragma_page_size()`);
    const { online, connected, memberships } = hub.connections;
    return {
      sampledAt: Date.now(),
      connections: { users: online.size, connections: connected.size, voiceChannels: memberships.size, maxUsers: server.max_users },
      bandwidth: { ...bandwidth, egressLimit: config.media.max_rtp_egress_bitrate },
      storage: {
        messages: { used: messageBytes, limit: messaging.stored_message_bytes },
        attachments: { used: attachmentBytes, limit: limits.stored_attachment_bytes, enabled: messaging.persistence },
        hostedAccounts: { used: hostedBytes, limit: limits.hosted_account_bytes, accounts: hosted, accountLimit: limits.hosted_accounts,
          registration: config["remote-account-host"].registration },
        customEmojis: { ...hub.customEmojis.usage(), limit: limits.stored_custom_emoji_bytes, countLimit: limits.custom_emoji_count },
        database: { bytes: bytes(databaseBytes) },
      },
    };
  }

  /** Process and media worker statistics. Media statistics are gathered asynchronously, so access is checked again after. */
  async diagnostics(peer: Peer, actor: Account) {
    const { hub } = this;
    hub.permissions.require(actor, "viewAdmin");
    const stats = await hub.media.diagnostics();
    hub.permissions.require(hub.verify(peer), "viewAdmin");
    const { online, connected, memberships } = hub.connections;
    return { users: online.size, connections: connected.size, activeChannels: memberships.size,
      memory: process.memoryUsage(), cpu: process.cpuUsage(), ...stats };
  }
}
