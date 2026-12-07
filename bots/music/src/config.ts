import { readFileSync } from "node:fs";
import { serverOrigin } from "korero-chat";
import { normalizeFingerprint } from "./bot/transport.ts";
import type { LogLevel } from "./utils/logger.ts";

export interface Config {
  korero: {
    origin: string;
    privateKey?: string;
    displayName: string;
    deviceName: string;
    invitation?: string;
    serverPassword?: string;
    tlsFingerprint?: string;
    caCertificates?: string;
  };
  /** Channel to join on start; without one the bot joins the first channel it may join. */
  channel: { preferred?: string; password?: string };
  commands: {
    prefix: string;
    allowedAccountIds: ReadonlySet<string>;
    /** Lets every member who can chat in the bot's channel control playback. */
    allowEveryone: boolean;
  };
  tools: { ytDlp: string; ffmpeg: string; ffprobe: string; deno: string; cookiesFile?: string };
  playback: {
    maxQueueSize: number;
    maxTrackDurationSeconds: number;
    defaultVolume: number;
    maxPlaylistItems: number;
    idleDisconnectSeconds: number;
    bufferMs: number;
  };
  limits: {
    extractConcurrency: number;
    extractTimeoutSeconds: number;
    /** Extraction requests one account may start per minute. */
    extractPerMinute: number;
    maxQueryLength: number;
    /** Commands of any kind one account may send per minute. */
    commandsPerMinute: number;
  };
  dataDir: string;
  log: { level: LogLevel; json: boolean };
}

type Environment = Record<string, string | undefined>;

export class ConfigError extends Error {
  override name = "ConfigError";
}

const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

function text(env: Environment, name: string) {
  const value = env[name]?.trim();
  return value ? value : undefined;
}

function required(env: Environment, name: string) {
  const value = text(env, name);
  if (!value) throw new ConfigError(`${name} is required.`);
  return value;
}

function integer(env: Environment, name: string, fallback: number, min: number, max: number) {
  const value = text(env, name);
  if (value === undefined) return fallback;
  if (!/^-?\d+$/.test(value)) throw new ConfigError(`${name} must be a whole number.`);
  const parsed = Number(value);
  if (parsed < min || parsed > max) throw new ConfigError(`${name} must be between ${min} and ${max}.`);
  return parsed;
}

function boolean(env: Environment, name: string, fallback: boolean) {
  const value = text(env, name)?.toLowerCase();
  if (value === undefined) return fallback;
  if (["1", "true", "yes", "on"].includes(value)) return true;
  if (["0", "false", "no", "off"].includes(value)) return false;
  throw new ConfigError(`${name} must be true or false.`);
}

function channelId(env: Environment, name: string) {
  const value = text(env, name);
  if (value === undefined) return undefined;
  if (!uuid.test(value)) throw new ConfigError(`${name} must be a channel UUID.`);
  return value.toLowerCase();
}

/** Reads a secret from `NAME`, or from the file named by `NAME_FILE` (for Docker secrets). */
function secret(env: Environment, name: string, read: (path: string) => string) {
  const path = text(env, `${name}_FILE`);
  if (path) {
    if (text(env, name)) throw new ConfigError(`Set only one of ${name} and ${name}_FILE.`);
    return read(path).trim() || undefined;
  }
  return text(env, name);
}

export function loadConfig(env: Environment = process.env, read = (path: string) => readFileSync(path, "utf8")): Config {
  let origin: string;
  try {
    origin = serverOrigin(required(env, "KORERO_SERVER_URL"));
  } catch (error) {
    throw error instanceof ConfigError ? error : new ConfigError(`KORERO_SERVER_URL: ${(error as Error).message}`);
  }
  const prefix = text(env, "BOT_PREFIX") ?? "!";
  if (prefix.length > 5 || /\s/.test(prefix)) throw new ConfigError("BOT_PREFIX must be 1–5 characters without spaces.");
  const allowed = (text(env, "BOT_ALLOWED_ACCOUNT_IDS") ?? "").split(/[\s,]+/).filter(Boolean);
  for (const id of allowed) if (!uuid.test(id)) throw new ConfigError(`BOT_ALLOWED_ACCOUNT_IDS contains an invalid account ID: ${id}`);
  const fingerprint = text(env, "KORERO_TLS_FINGERPRINT");
  const caFile = text(env, "KORERO_CA_FILE");
  const level = (text(env, "LOG_LEVEL") ?? "info").toLowerCase();
  if (!["debug", "info", "warn", "error"].includes(level)) throw new ConfigError("LOG_LEVEL must be debug, info, warn or error.");
  const format = (text(env, "LOG_FORMAT") ?? "text").toLowerCase();
  if (format !== "text" && format !== "json") throw new ConfigError("LOG_FORMAT must be text or json.");

  for (const name of ["KORERO_COMMAND_CHANNEL_ID", "KORERO_VOICE_CHANNEL_ID", "KORERO_VOICE_CHANNEL_PASSWORD"]) {
    if (text(env, name)) {
      throw new ConfigError(`${name} is no longer used: the bot takes commands in the channel it is in. Use KORERO_CHANNEL_ID (optional) to choose that channel.`);
    }
  }
  return {
    korero: {
      origin,
      privateKey: secret(env, "KORERO_PRIVATE_KEY", read),
      displayName: text(env, "KORERO_DISPLAY_NAME") ?? "Music Bot",
      deviceName: text(env, "KORERO_DEVICE_NAME") ?? "YouTube Music Bot",
      invitation: secret(env, "KORERO_INVITATION", read),
      serverPassword: secret(env, "KORERO_SERVER_PASSWORD", read),
      tlsFingerprint: fingerprint ? normalizeFingerprint(fingerprint) : undefined,
      caCertificates: caFile ? read(caFile) : undefined,
    },
    channel: {
      preferred: channelId(env, "KORERO_CHANNEL_ID"),
      password: secret(env, "KORERO_CHANNEL_PASSWORD", read),
    },
    commands: {
      prefix,
      allowedAccountIds: new Set(allowed.map((id) => id.toLowerCase())),
      allowEveryone: boolean(env, "BOT_ALLOW_EVERYONE", false),
    },
    tools: {
      ytDlp: text(env, "YTDLP_BIN") ?? "yt-dlp",
      ffmpeg: text(env, "FFMPEG_BIN") ?? "ffmpeg",
      ffprobe: text(env, "FFPROBE_BIN") ?? "ffprobe",
      deno: text(env, "DENO_BIN") ?? "deno",
      cookiesFile: text(env, "YTDLP_COOKIES_FILE"),
    },
    playback: {
      maxQueueSize: integer(env, "MAX_QUEUE_SIZE", 50, 1, 1000),
      maxTrackDurationSeconds: integer(env, "MAX_TRACK_DURATION_SECONDS", 7200, 10, 86_400),
      defaultVolume: integer(env, "DEFAULT_VOLUME", 50, 0, 100),
      maxPlaylistItems: integer(env, "MAX_PLAYLIST_ITEMS", 25, 0, 200),
      idleDisconnectSeconds: integer(env, "IDLE_DISCONNECT_SECONDS", 0, 0, 86_400),
      bufferMs: integer(env, "AUDIO_BUFFER_MS", 3000, 200, 30_000),
    },
    limits: {
      extractConcurrency: integer(env, "EXTRACT_CONCURRENCY", 2, 1, 8),
      extractTimeoutSeconds: integer(env, "EXTRACT_TIMEOUT_SECONDS", 60, 5, 600),
      extractPerMinute: integer(env, "EXTRACT_PER_MINUTE", 6, 1, 120),
      maxQueryLength: integer(env, "MAX_QUERY_LENGTH", 200, 10, 1000),
      commandsPerMinute: integer(env, "COMMANDS_PER_MINUTE", 30, 1, 1000),
    },
    dataDir: text(env, "BOT_DATA_DIR") ?? "./data",
    log: { level: level as LogLevel, json: format === "json" },
  };
}
