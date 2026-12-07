import { join } from "node:path";
import type { Config } from "../config.ts";
import { MusicController } from "../queue/manager.ts";
import { Backoff, RateLimiter } from "../utils/limits.ts";
import { errorMessage, type Logger } from "../utils/logger.ts";
import { plainText, type Content } from "../utils/rich.ts";
import { AudioOutput, SendOnlyMediaAdapter, type SpeakBlock, type VoiceStatus } from "../voice/media-adapter.ts";
import { AudioPlayer } from "../voice/player.ts";
import { YoutubeExtractor } from "../youtube/extractor.ts";
import { KoreroConnection } from "./client.ts";
import { CommandRouter } from "./commands.ts";
import type { IdentityRecord } from "./identity.ts";
import { Authorizer } from "./permissions.ts";
import { KnownServers } from "./known-servers.ts";
import { createTransport } from "./transport.ts";

const blockReasons: Record<SpeakBlock, string> = {
  muted: "I'm muted",
  adminMuted: "a moderator muted me",
  deafened: "I'm deafened",
  adminDeafened: "a moderator deafened me",
  afk: "I've been marked AFK",
  talkPower: "I don't have enough talk power for this channel (ask a moderator to grant talk or lower the channel's needed talk power)",
  notMember: "I'm not in the channel yet",
  otherChannel: "I'm not allowed to play in this channel",
};

/** Posts bot notices, dropping repeats and capping bursts so a failing queue cannot flood the channel. */
export class Announcer {
  private last = "";
  private readonly limiter: RateLimiter;
  private readonly send: (content: Content) => void;

  constructor(send: (content: Content) => void, limiter = new RateLimiter(8, 30_000)) {
    this.send = send;
    this.limiter = limiter;
  }

  announce(content: Content) {
    const text = plainText(content);
    if (text === this.last || this.limiter.take("announce")) return;
    this.last = text;
    this.send(content);
  }

  /** Lets the next identical notice through, for example after the situation changed. */
  forget() {
    this.last = "";
  }
}

/** Builds the bot from its parts and connects the events between them. */
export class MusicBot {
  readonly connection: KoreroConnection;
  readonly controller: MusicController;
  private readonly config: Config;
  private readonly logger: Logger;
  private readonly adapter: SendOnlyMediaAdapter;
  private readonly player: AudioPlayer;
  private readonly announcer: Announcer;
  private readonly voiceRetry = new Backoff({ initialMs: 5000, maxMs: 120_000 });
  private voiceRetryTimer?: ReturnType<typeof setTimeout>;
  private idleTimer?: ReturnType<typeof setTimeout>;
  private lastBlock: SpeakBlock | null = null;
  private lastError: string | null = null;
  private lastChannel: string | null = null;

  constructor(config: Config, identity: IdentityRecord, logger: Logger) {
    this.config = config;
    this.logger = logger;
    const output = new AudioOutput();
    this.adapter = new SendOnlyMediaAdapter(output, logger.child("voice"), { status: (status) => this.onVoiceStatus(status) });
    const knownServers = config.korero.tlsFingerprint || config.korero.caCertificates ? undefined : new KnownServers(config.dataDir);
    const transport = createTransport({ fingerprint: config.korero.tlsFingerprint, ca: config.korero.caCertificates }, knownServers, {
      trustedNew: (server, fingerprint) => logger.warn("Trusting the server's self-signed TLS certificate on first use. " +
        "Compare this fingerprint with the server's before relying on the connection", { server, fingerprint, file: knownServers?.file }),
    });
    this.connection = new KoreroConnection({
      origin: config.korero.origin, displayName: config.korero.displayName, deviceName: config.korero.deviceName,
      invitation: config.korero.invitation, serverPassword: config.korero.serverPassword,
      preferredChannelId: config.channel.preferred, preferredChannelPassword: config.channel.password,
      fatalError: () => knownServers?.mismatch,
    }, identity, this.adapter, { transport }, logger.child("korero"));
    this.announcer = new Announcer((content) => void this.connection.send(content));
    const extractor = new YoutubeExtractor({
      ytDlp: config.tools.ytDlp, deno: config.tools.deno, ffmpeg: config.tools.ffmpeg, cookiesFile: config.tools.cookiesFile,
      cacheDir: join(config.dataDir, "cache", "yt-dlp"), timeoutMs: config.limits.extractTimeoutSeconds * 1000,
      concurrency: config.limits.extractConcurrency, logger: logger.child("yt-dlp"),
    });
    this.player = new AudioPlayer({
      source: { command: extractor.command, args: (track) => extractor.streamArgs(track) },
      ffmpeg: config.tools.ffmpeg, sink: output, logger: logger.child("player"),
      bufferMs: config.playback.bufferMs, volume: config.playback.defaultVolume,
      startTimeoutMs: config.limits.extractTimeoutSeconds * 1000 + 30_000,
    });
    this.controller = new MusicController({
      player: this.player, extractor, logger: logger.child("queue"),
      voice: { join: () => this.connection.join(), leave: () => this.connection.leave() },
      announce: (text) => this.announcer.announce(text),
      maxQueueSize: config.playback.maxQueueSize, maxTrackDurationSeconds: config.playback.maxTrackDurationSeconds,
      maxPlaylistItems: config.playback.maxPlaylistItems, volume: config.playback.defaultVolume,
    });
    const authorizer = new Authorizer(config.commands.allowedAccountIds, config.commands.allowEveryone);
    logger.info(`Access: ${authorizer.describe()}`);
    const router = new CommandRouter({
      controller: this.controller, authorizer, prefix: config.commands.prefix, maxQueryLength: config.limits.maxQueryLength,
      extractionLimiter: new RateLimiter(config.limits.extractPerMinute, 60_000), logger: logger.child("commands"),
      voice: { join: () => this.joinVoice(), leave: () => this.controller.leave(), describe: () => this.describeVoice(),
        wake: () => this.connection.wake() },
    }, new RateLimiter(config.limits.commandsPerMinute, 60_000));
    const respond = { send: (content: Content) => this.connection.send(content),
      edit: (messageId: string, content: Content) => this.connection.edit(messageId, content) };
    this.connection.on("command", (message) => {
      void router.handle(message.text, { accountId: message.senderId, displayName: message.senderName ?? "someone" }, respond);
    });
    this.connection.on("channel", (channelId) => this.onChannel(channelId));
    this.connection.on("offline", () => this.controller.setVoiceReady(false));
    this.controller.on("state", (state) => {
      if (state !== "idle") clearTimeout(this.idleTimer);
    });
    this.controller.on("idle", () => this.scheduleIdleLeave());
  }

  start() {
    return this.connection.start();
  }

  private async joinVoice() {
    await this.connection.join();
  }

  private describeVoice() {
    const status = this.adapter.status;
    const name = this.connection.channelName();
    if (!this.connection.isOnline) return "I'm reconnecting to the server.";
    if (!this.connection.inVoice) return `I'm not in ${name} right now; use ${this.config.commands.prefix}join.`;
    if (status.blocked && status.blocked !== "notMember") return `In ${name}, but I can't speak: ${blockReasons[status.blocked]}.`;
    if (status.error) return `In ${name}; the voice connection is recovering (${status.error}).`;
    return status.publishing ? `In ${name}.` : `Connecting audio in ${name}…`;
  }

  private onVoiceStatus(status: VoiceStatus) {
    const ready = status.publishing && status.channelId !== null && status.channelId === this.connection.channelId;
    this.controller.setVoiceReady(ready);
    if (status.channelId === null) return;
    if (status.blocked !== this.lastBlock) {
      const previous = this.lastBlock;
      this.lastBlock = status.blocked;
      if (status.blocked && status.blocked !== "notMember") {
        this.announcer.announce(`I can't play audio: ${blockReasons[status.blocked]}.${this.controller.active ? " Playback is on hold." : ""}`);
      } else if (!status.blocked && previous && previous !== "notMember" && this.controller.active) {
        this.announcer.forget();
        this.announcer.announce("I can speak again; resuming.");
      }
    }
    if (status.error !== this.lastError) {
      this.lastError = status.error;
      if (status.error) this.logger.warn("Voice connection problem", { error: status.error });
    }
  }

  /**
   * The bot plays wherever it is. Moved by a moderator, it carries on (and takes commands) in the new channel.
   * Dropped from its channel while it should be in one, it tries to rejoin, falling back to the first accessible one.
   */
  private onChannel(channelId: string | null) {
    this.controller.setVoiceReady(false);
    this.lastBlock = null;
    if (channelId) {
      this.voiceRetry.reset();
      clearTimeout(this.voiceRetryTimer);
      const moved = this.lastChannel !== null && this.lastChannel !== channelId;
      this.lastChannel = channelId;
      if (moved) {
        this.announcer.forget();
        this.announcer.announce(`I'm now in ${this.connection.channelName(channelId)}${this.controller.active ? "; the music continues here" : ""}.`);
      }
      return;
    }
    if (this.connection.isOnline && this.connection.wantsVoice) this.scheduleVoiceRetry();
  }

  /** The bot lost its channel (removed from it, or it became inaccessible); try again with backoff. */
  private scheduleVoiceRetry() {
    clearTimeout(this.voiceRetryTimer);
    const delay = this.voiceRetry.next();
    this.logger.info("Not in a channel; will try to rejoin", { retryInSeconds: Math.round(delay / 1000) });
    this.voiceRetryTimer = setTimeout(() => {
      if (!this.connection.isOnline || this.connection.inVoice || !this.connection.wantsVoice) return;
      this.connection.join().catch((error: unknown) => {
        this.logger.warn("Rejoining voice failed", { error: errorMessage(error) });
        this.scheduleVoiceRetry();
      });
    }, delay);
  }

  private scheduleIdleLeave() {
    clearTimeout(this.idleTimer);
    const seconds = this.config.playback.idleDisconnectSeconds;
    if (!seconds) return;
    this.idleTimer = setTimeout(() => {
      if (this.controller.active || !this.connection.inVoice) return;
      this.logger.info("Leaving voice after being idle");
      this.connection.leave().catch((error: unknown) => this.logger.warn("Could not leave voice", { error: errorMessage(error) }));
    }, seconds * 1000);
  }

  /** Stops playback, kills child processes and signs out. */
  async stop() {
    clearTimeout(this.idleTimer);
    clearTimeout(this.voiceRetryTimer);
    this.controller.stop();
    this.player.stop();
    await this.connection.stop();
  }
}
