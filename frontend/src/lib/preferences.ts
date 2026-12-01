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
  globalTalkShortcut: boolean;
  activityThreshold: number;
  activityHoldMs: number;
  noiseGate: boolean;
  gateThresholdDb: number;
  gateAttenuationDb: number;
  gateHoldMs: number;
  noiseSuppression: boolean;
  /** Desktop only: use DeepFilterNet3 instead of the browser's noise suppression. */
  deepFilter: boolean;
  automaticGain: boolean;
  echoCancellation: boolean;
}

export const defaultAudio: AudioPreferences = {
  input: "", output: "", inputLevel: 100, outputLevel: 100,
  transmitMode: "automatic", activityThreshold: 8, activityHoldMs: 250,
  talkShortcut: { code: "KeyV", alt: true, ctrl: false, shift: false, meta: false }, globalTalkShortcut: false,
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

export function getSavedPassword(origin: string, serverId: string, channelId = "") {
  return preferences.passwords.get([origin, serverId, channelId]).then((record) => record?.password);
}

export async function getLocalBookmarkPasswords(servers: SavedServer[]) {
  const origins = servers.map(({ origin }) => origin);
  const records = await preferences.passwords.where("origin").anyOf(origins).and(({ channelId }) => !channelId).toArray();
  return records.map(({ origin, serverId, password }) => ({ origin, serverId, password }));
}

export async function saveBookmarkPasswords(entries: { origin: string; serverId: string; password: string }[]) {
  if (entries.length) await preferences.passwords.bulkPut(entries.map((entry) => ({ ...entry, channelId: "" })));
}

export function savePassword(origin: string, serverId: string, password: string, channelId = "") {
  return preferences.passwords.put({ origin, serverId, channelId, password });
}

export function forgetPassword(origin: string, serverId: string, channelId = "", rejectedPassword?: string) {
  const records = preferences.passwords.where("[origin+serverId+channelId]").equals([origin, serverId, channelId]);
  return records.and(({ password }) => rejectedPassword === undefined || rejectedPassword === password).delete();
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
  const resolutions = source === "camera" ? [360, 480, 720, 1080] : [360, 480, 720, 1080, 1440];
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
