import { invokeHost, tauriApp } from "./connection/tauri";
import type { DeviceIdentity } from "korero-chat/source";
import Dexie, { type Table } from "dexie";
import type { ScreenPlayback } from "./media/screen-popout";
import type { TalkShortcut } from "./media/talk-shortcut";

/** `autoConnect` is absent for servers that connect on startup; `false` opts a server out. */
export interface SavedServer { origin: string; name: string; passwordRequired?: boolean; autoConnect?: boolean }
export type { DeviceIdentity };
export interface TrustRecord { origin: string; fingerprint: string }
type PasswordKey = [origin: string, serverId: string, channelId: string];
interface SavedPassword { origin: string; serverId: string; channelId: string; password: string }
export interface AudioPreferences {
  input: string;
  output: string;
  inputLevel: number;
  outputLevel: number;
  transmitMode: "automatic" | "open" | "activity" | "pushToTalk" | "toggleToTalk";
  talkShortcut: TalkShortcut;
  activityThreshold: number;
  activityHoldMs: number;
  noiseGate: boolean;
  gateThresholdDb: number;
  gateAttenuationDb: number;
  gateHoldMs: number;
  noiseSuppression: boolean;
  /** Desktop enhanced noise suppression. Keep the stored key for existing profiles. */
  deepFilter: boolean;
  automaticGain: boolean;
  echoCancellation: boolean;
}

export const defaultAudio: AudioPreferences = {
  input: "", output: "", inputLevel: 100, outputLevel: 100,
  transmitMode: "automatic", activityThreshold: 8, activityHoldMs: 250,
  talkShortcut: { keys: ["Alt", "KeyV"] },
  noiseGate: false, gateThresholdDb: -45, gateAttenuationDb: 30, gateHoldMs: 150,
  noiseSuppression: true, deepFilter: false, automaticGain: true, echoCancellation: true,
};

class Preferences extends Dexie {
  declare servers: Table<SavedServer, string>;
  declare trust: Table<TrustRecord, string>;
  declare identities: Table<DeviceIdentity & { id: "default" }, "default">;
  declare local: Table<{ key: string; value: unknown }, string>;
  declare passwords: Table<SavedPassword, PasswordKey>;

  constructor() {
    super("korero-device");
    this.version(1).stores({ servers: "&origin", trust: "&origin", local: "&key" });
    this.version(2).stores({ identities: "&id" });
    this.version(3).stores({ passwords: "[origin+serverId+channelId], origin" });
  }
}

export const preferences = new Preferences();

async function passwordCredential(origin: string, serverId: string, channelId: string) {
  const bytes = new TextEncoder().encode(JSON.stringify([origin, serverId, channelId]));
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return "password:" + Array.from(digest, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

export async function getSavedPassword(origin: string, serverId: string, channelId = "") {
  const record = await preferences.passwords.get([origin, serverId, channelId]);
  if (!tauriApp()) return record?.password;
  const key = await passwordCredential(origin, serverId, channelId);
  const password = await invokeHost<string | null>("credential_read", { key });
  if (password) return password;
  if (record?.password) {
    await savePassword(origin, serverId, record.password, channelId);
    return record.password;
  }
}

export async function getLocalBookmarkPasswords(servers: SavedServer[]) {
  const records = await preferences.passwords.where("origin").anyOf(servers.map(({ origin }) => origin)).and(({ channelId }) => !channelId).toArray();
  const passwords = await Promise.all(records.map(async ({ origin, serverId, password }) =>
    ({ origin, serverId, password: tauriApp() ? await getSavedPassword(origin, serverId) : password })));
  return passwords.filter((entry): entry is { origin: string; serverId: string; password: string } => Boolean(entry.password));
}

export async function saveBookmarkPasswords(entries: { origin: string; serverId: string; password: string }[]) {
  if (tauriApp()) {
    for (const { origin, serverId, password } of entries) await savePassword(origin, serverId, password);
  } else if (entries.length) {
    await preferences.passwords.bulkPut(entries.map((entry) => ({ ...entry, channelId: "" })));
  }
}

export async function savePassword(origin: string, serverId: string, password: string, channelId = "") {
  if (tauriApp()) {
    await invokeHost("credential_write", { key: await passwordCredential(origin, serverId, channelId), value: password });
    password = "";
  }
  return preferences.passwords.put({ origin, serverId, channelId, password });
}

export async function forgetPassword(origin: string, serverId: string, channelId = "", rejectedPassword?: string) {
  if (tauriApp()) {
    if (rejectedPassword !== undefined && await getSavedPassword(origin, serverId, channelId) !== rejectedPassword) return 0;
    await invokeHost("credential_delete", { key: await passwordCredential(origin, serverId, channelId) });
  }
  const records = preferences.passwords.where("[origin+serverId+channelId]").equals([origin, serverId, channelId]);
  return records.and(({ password }) => tauriApp() || rejectedPassword === undefined || rejectedPassword === password).delete();
}

export async function forgetPasswordsOnServer(origin: string) {
  const entries = preferences.passwords.where("origin").equals(origin);
  if (tauriApp()) {
    for (const { serverId, channelId } of await entries.toArray()) {
      await forgetPassword(origin, serverId, channelId);
    }
  } else await entries.delete();
}

export type CaptureAudioMode = "none" | "source" | "applications";

export interface CapturePreferences {
  /** null shares the source's native resolution. */
  resolution: number | null;
  frameRate: number;
  videoBitrate: number;
  audioMode: CaptureAudioMode;
  /** Level, in percent, applied to the audio viewers hear. */
  audioVolume?: number;
  /** Camera only: the chosen video input, or undefined for the system default. */
  deviceId?: string;
}

export const defaultScreenCapture: CapturePreferences = { resolution: 1080, frameRate: 30, videoBitrate: 6_000_000, audioMode: "source" };
export const defaultCameraCapture: CapturePreferences = { resolution: 720, frameRate: 30, videoBitrate: 2_000_000, audioMode: "none" };

export async function getCapturePreferences(source: "screen" | "camera"): Promise<CapturePreferences> {
  const fallback = source === "camera" ? defaultCameraCapture : defaultScreenCapture;
  const { value } = await preferences.local.get(`capture:${source}`) ?? {};
  if (!value || typeof value !== "object") return fallback;
  const saved = value as Partial<CapturePreferences>;
  const resolutions = source === "camera" ? [360, 480, 720, 1080] : [360, 480, 720, 1080, 1440, 2160];
  const resolution = saved.resolution === null ? null
    : resolutions.includes(saved.resolution as number) ? saved.resolution! : fallback.resolution;
  const frameRate = [5, 15, 30, 60].includes(saved.frameRate as number) ? saved.frameRate! : fallback.frameRate;
  const minimum = source === "camera" ? 200_000 : 500_000;
  const maximum = source === "camera" ? 6_000_000 : 12_000_000;
  const videoBitrate = typeof saved.videoBitrate === "number" && Number.isFinite(saved.videoBitrate) &&
    saved.videoBitrate >= minimum && saved.videoBitrate <= maximum ? saved.videoBitrate : fallback.videoBitrate;
  const audioModes: CaptureAudioMode[] = source === "camera" ? ["none"] : ["none", "source", "applications"];
  const audioMode = audioModes.includes(saved.audioMode as CaptureAudioMode) ? saved.audioMode! : fallback.audioMode;
  const deviceId = source === "camera" && typeof saved.deviceId === "string" && saved.deviceId ? saved.deviceId : undefined;
  const audioVolume = typeof saved.audioVolume === "number" && Number.isInteger(saved.audioVolume) &&
    saved.audioVolume >= 0 && saved.audioVolume <= 100 ? saved.audioVolume : undefined;
  return {
    resolution, frameRate, videoBitrate, audioMode,
    ...(audioVolume === undefined ? {} : { audioVolume }), ...(deviceId ? { deviceId } : {}),
  };
}

export function saveCapturePreferences(source: "screen" | "camera", value: CapturePreferences) {
  return preferences.local.put({ key: `capture:${source}`, value });
}

export const defaultMemberVolume = 100;
export const maxMemberVolume = 400;

export async function getMemberVolumes(serverId: string) {
  const { value } = await preferences.local.get(`member-volumes:${serverId}`) ?? {};
  if (!value || typeof value !== "object") return {};
  return Object.fromEntries(Object.entries(value).filter(([, level]) =>
    typeof level === "number" && Number.isInteger(level) && level >= 0 && level <= maxMemberVolume && level !== defaultMemberVolume));
}

export async function saveMemberVolumes(serverId: string, value: Record<string, number>) {
  await preferences.local.put({ key: `member-volumes:${serverId}`, value });
}

export const defaultScreenPlayback: ScreenPlayback = { muted: false, volume: 1 };

export async function getScreenPlayback(): Promise<ScreenPlayback> {
  const { value } = await preferences.local.get("screen-playback") ?? {};
  const saved = (value && typeof value === "object" ? value : {}) as Partial<ScreenPlayback>;
  const volume = typeof saved.volume === "number" && Number.isFinite(saved.volume)
    ? Math.min(1, Math.max(0, saved.volume)) : defaultScreenPlayback.volume;
  return { muted: typeof saved.muted === "boolean" ? saved.muted : defaultScreenPlayback.muted, volume };
}

/** `screen` fills the whole display; `window` fills only the app window. */
export type ScreenFullscreenMode = "screen" | "window";
export const defaultScreenFullscreen: ScreenFullscreenMode = "screen";

export async function getScreenFullscreen(): Promise<ScreenFullscreenMode> {
  const { value } = await preferences.local.get("screen-fullscreen") ?? {};
  return value === "window" || value === "screen" ? value : defaultScreenFullscreen;
}

export function saveScreenFullscreen(value: ScreenFullscreenMode) {
  return preferences.local.put({ key: "screen-fullscreen", value });
}

export function saveScreenPlayback(value: ScreenPlayback) {
  return preferences.local.put({ key: "screen-playback", value: { muted: value.muted, volume: value.volume } });
}

/** An audio file the user chose to play for one of the app's sounds. */
export interface SoundFile { name: string; data: ArrayBuffer }

export async function getSoundFile(sound: string): Promise<SoundFile | undefined> {
  const { value } = await preferences.local.get(`sound-file:${sound}`) ?? {};
  const file = value as Partial<SoundFile> | undefined;
  return file && typeof file.name === "string" && file.data instanceof ArrayBuffer ? { name: file.name, data: file.data } : undefined;
}

export function saveSoundFile(sound: string, file: SoundFile) {
  return preferences.local.put({ key: `sound-file:${sound}`, value: file });
}

export function removeSoundFile(sound: string) {
  return preferences.local.delete(`sound-file:${sound}`);
}
