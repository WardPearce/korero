export type NotificationKind = "pokes" | "mentions" | "directMessages";
export const notificationKinds: readonly NotificationKind[] = ["pokes", "mentions", "directMessages"];

export interface KindPreferences {
  /** Off silences this kind entirely: no pop-up, sound or system notification. */
  enabled: boolean;
  sound: boolean;
  /** Show a system notification when it arrives while Korero.chat is in the background. */
  system: boolean;
}

/** A person whose pokes this device ignores. Account ids are per server. */
export interface MutedPoker { serverId: string; accountId: string; displayName: string }

export interface NotificationPreferences {
  /** Off silences every kind at once, keeping each kind's own settings for when it is turned back on. */
  enabled: boolean;
  /** Include message text in system notifications. Off by default because direct messages are end-to-end encrypted. */
  previews: boolean;
  pokes: KindPreferences;
  mentions: KindPreferences;
  directMessages: KindPreferences;
  mutedPokers: MutedPoker[];
}

const defaultKind: Readonly<KindPreferences> = { enabled: true, sound: true, system: true };

export function defaultNotificationPreferences(): NotificationPreferences {
  return { enabled: true, previews: false, pokes: { ...defaultKind }, mentions: { ...defaultKind }, directMessages: { ...defaultKind }, mutedPokers: [] };
}

const storageKey = "korero:notifications";
/** Poke settings saved before notifications had their own settings page. */
const legacyPokeKey = "korero:pokes";

function isMutedEntry(value: unknown): value is MutedPoker {
  if (!value || typeof value !== "object") return false;
  const entry = value as Record<string, unknown>;
  return typeof entry.serverId === "string" && typeof entry.accountId === "string" && typeof entry.displayName === "string";
}

function readKind(saved: unknown): KindPreferences {
  const value = saved && typeof saved === "object" ? saved as Partial<KindPreferences> : {};
  return {
    enabled: typeof value.enabled === "boolean" ? value.enabled : defaultKind.enabled,
    sound: typeof value.sound === "boolean" ? value.sound : defaultKind.sound,
    system: typeof value.system === "boolean" ? value.system : defaultKind.system,
  };
}

function readLegacyPokes(): Partial<NotificationPreferences> {
  const saved = JSON.parse(localStorage.getItem(legacyPokeKey) ?? "null") as Record<string, unknown> | null;
  if (!saved) return {};
  return {
    pokes: readKind({ enabled: saved.doNotDisturb !== true, sound: saved.sound, system: saved.notifications }),
    mutedPokers: Array.isArray(saved.muted) ? saved.muted.filter(isMutedEntry) : [],
  };
}

export function readNotificationPreferences(): NotificationPreferences {
  try {
    const raw = localStorage.getItem(storageKey);
    if (!raw) return { ...defaultNotificationPreferences(), ...readLegacyPokes() };
    const saved = JSON.parse(raw) as Partial<NotificationPreferences> | null;
    return {
      enabled: typeof saved?.enabled === "boolean" ? saved.enabled : true,
      previews: saved?.previews === true,
      pokes: readKind(saved?.pokes),
      mentions: readKind(saved?.mentions),
      directMessages: readKind(saved?.directMessages),
      mutedPokers: Array.isArray(saved?.mutedPokers) ? saved.mutedPokers.filter(isMutedEntry) : [],
    };
  } catch {
    return defaultNotificationPreferences();
  }
}

export function saveNotificationPreferences(value: NotificationPreferences): boolean {
  try {
    localStorage.setItem(storageKey, JSON.stringify(value));
    localStorage.removeItem(legacyPokeKey);
    return true;
  } catch {
    return false;
  }
}

export function isMutedPoker(preferences: NotificationPreferences, serverId: string, accountId: string) {
  return preferences.mutedPokers.some((entry) => entry.serverId === serverId && entry.accountId === accountId);
}
