import { eq } from "drizzle-orm";
import type { Config } from "../config";
import { DEFAULT_ROLE_KEY, INITIAL_ROLE, type Queries, type Role, type Store } from "../database";
import { settings } from "../database/schema";
import { bytesPerMiB, defaultAfkTimeoutMinutes, defaultAttachmentMiB, maxAfkTimeoutMinutes, maxSupportedAttachmentMiB } from "../protocol";
import { fail, ProtocolError } from "../security/errors";

/** Writes one row of the `settings` table, or deletes it when `value` is null. */
export function saveSetting(db: Queries, key: string, value: string | null) {
  if (value === null) db.delete(settings).where(eq(settings.key, key)).run();
  else db.insert(settings).values({ key, value }).onConflictDoUpdate({ target: settings.key, set: { value } }).run();
}

/** Server preferences that administrators change at runtime, loaded from the `settings` table. */
export class ServerSettings {
  motd: string;
  motdHtml: string;
  defaultRole: Role;
  /** The administrator's choice, or null to use the configured bitrate. */
  defaultAudioBitrate: number | null;
  maxAttachmentMiB: number;
  /** Zero turns the AFK timer off. */
  afkTimeoutMinutes: number;
  banner: string | null;

  constructor(db: Store, private readonly config: Config) {
    const read = (key: string) => db.select().from(settings).where(eq(settings.key, key)).get()?.value;
    this.banner = read("bannerImageUrl") ?? null;
    this.motd = read("motd") ?? "";
    this.motdHtml = read("motdHtml") ?? "";
    this.defaultRole = read(DEFAULT_ROLE_KEY) ?? INITIAL_ROLE;
    const bitrate = read("defaultAudioBitrate");
    this.defaultAudioBitrate = bitrate === undefined ? null : Number(bitrate);
    const attachmentLimit = Number(read("maxAttachmentMiB"));
    this.maxAttachmentMiB = Number.isInteger(attachmentLimit) && attachmentLimit >= 1
      ? Math.min(attachmentLimit, this.maxSupportedAttachmentMiB) : defaultAttachmentMiB;
    const afkTimeout = Number(read("afkTimeoutMinutes") ?? defaultAfkTimeoutMinutes);
    this.afkTimeoutMinutes = Number.isInteger(afkTimeout) && afkTimeout >= 0 && afkTimeout <= maxAfkTimeoutMinutes
      ? afkTimeout : defaultAfkTimeoutMinutes;
  }

  /** Set when the environment fixes the bitrate, so administrators cannot change it. */
  get audioBitrateLocked() {
    return process.env.VOICE_MEDIA_TARGET_AUDIO_BITRATE !== undefined;
  }

  get targetAudioBitrate() {
    return this.audioBitrateLocked ? this.config.media.target_audio_bitrate :
      this.defaultAudioBitrate ?? this.config.media.target_audio_bitrate;
  }

  /** The largest file limit administrators may choose, bounded by the persistent attachment storage pool. */
  get maxSupportedAttachmentMiB() {
    return maxSupportedAttachmentMiB(this.config.limits.stored_attachment_bytes);
  }

  get maxAttachmentBytes() {
    return this.maxAttachmentMiB * bytesPerMiB;
  }

  get bannerImageUrl() { return this.visibleImage(this.banner); }

  attachmentTooLarge(): never {
    throw new ProtocolError("LIMIT", `Attachments are limited to ${this.maxAttachmentMiB} MiB per file.`);
  }

  /** Checks an image URL a person entered against `server.image_hosts`. */
  imageUrl(value: string) {
    const url = URL.parse(value);
    if (!url || url.protocol !== "https:" || url.username || url.password || url.href.length > 512) fail("INVALID_REQUEST");
    if (!this.imageHostAllowed(url.hostname)) {
      throw new ProtocolError("FORBIDDEN", "Images must come from a host this server allows.");
    }
    return url.href;
  }

  /** Stored URLs are rechecked so tightening `server.image_hosts` takes effect immediately. */
  visibleImage(value: string | null) {
    const url = value ? URL.parse(value) : null;
    return url && this.imageHostAllowed(url.hostname) ? value : null;
  }

  private imageHostAllowed(host: string) {
    const hosts = this.config.server.image_hosts;
    return !hosts.length || hosts.includes(host.toLowerCase());
  }
}
