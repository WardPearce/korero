import { EventEmitter } from "node:events";
import { KoreroClient, type ChannelMessage, type IdentityAction, type SessionOptions, type Snapshot, type VoiceState } from "korero-chat";
import { Backoff } from "../utils/limits.ts";
import { errorMessage, type Logger } from "../utils/logger.ts";
import type { SendOnlyMediaAdapter } from "../voice/media-adapter.ts";
import type { IdentityRecord } from "./identity.ts";
import { fit, type Content } from "../utils/rich.ts";

export interface ConnectionSettings {
  origin: string;
  displayName: string;
  deviceName: string;
  invitation?: string;
  serverPassword?: string;
  /** Channel to join first; when absent or unavailable, the first channel the bot can join. */
  preferredChannelId?: string;
  preferredChannelPassword?: string;
  /** A problem found outside the SDK's errors that retrying cannot fix, such as a changed server certificate. */
  fatalError?: () => Error | undefined;
}

export interface ConnectionEvents {
  online: [Snapshot];
  offline: [string];
  /** A live message in the bot's channel from someone other than the bot. */
  command: [ChannelMessage];
  /** The channel this connection is joined to changed, including moves by moderators. */
  channel: [string | null];
  /** Reconnecting hit a problem retrying cannot fix; the bot should stop. */
  fatal: [Error];
}

type ClientFactory = (origin: string, options: SessionOptions) => KoreroClient;

const maxMessageLength = 4000;

/** A problem the operator has to fix, such as a missing invitation; retrying would only hammer the server. */
export class SetupError extends Error {
  override name = "SetupError";
}

const codeOf = (error: unknown) => (error as { code?: string } | null)?.code;

function isFatal(error: unknown) {
  return error instanceof SetupError || (error instanceof Error && error.name === "ServerOutdatedError");
}

function registrationProblem(error: unknown) {
  switch (codeOf(error)) {
    case "FORBIDDEN": return new SetupError("This server does not allow new accounts. Ask an admin for an invitation (KORERO_INVITATION).");
    case "AUTH_FAILED": return new SetupError("Registration needs a valid, unused invitation. Set KORERO_INVITATION.");
    case "CONFLICT": return new SetupError("The server password is wrong or missing. Set KORERO_SERVER_PASSWORD.");
    default: return error;
  }
}

/**
 * The channels to try, in order: the preferred one, then every channel in the server's display order that the bot
 * may join (the snapshot lists only those) and that has no password, unless it is the preferred one with its password.
 */
export function channelCandidates(snapshot: Snapshot, preferredId?: string, preferredPassword?: string) {
  const preferred = preferredId ? snapshot.channels.find(({ id }) => id === preferredId) : undefined;
  const usable = (channel: Snapshot["channels"][number]) =>
    !channel.passwordRequired || (channel.id === preferredId && Boolean(preferredPassword));
  return [...(preferred && usable(preferred) ? [preferred] : []),
    ...snapshot.channels.filter((channel) => channel !== preferred && usable(channel))];
}

/** This connection's own entry in its channel's member list, or undefined when it is not in a channel. */
export function selfMember(snapshot: Snapshot) {
  return snapshot.members.find(({ connectionId }) => connectionId === snapshot.connectionId);
}

/**
 * One signed-in connection to the Korero server that survives drops.
 *
 * The bot lives in one channel at a time, its home: it joins the preferred or first accessible channel on start,
 * takes commands from that channel's chat and follows it, so it still hears commands after leaving voice. A moderator
 * moving the bot makes the new channel its home.
 *
 * The SDK client is single-use: once its socket closes it cannot reconnect. This class replaces it with a fresh client,
 * logs in again with the same identity and rejoins its home channel. Only one client exists at a time, so there is
 * never more than one connection or audio producer.
 */
export class KoreroConnection extends EventEmitter<ConnectionEvents> {
  private readonly settings: ConnectionSettings;
  private readonly identity: IdentityRecord;
  private readonly adapter: SendOnlyMediaAdapter;
  private readonly options: SessionOptions;
  private readonly logger: Logger;
  private readonly factory: ClientFactory;
  private readonly backoff = new Backoff({ initialMs: 1000, maxMs: 120_000 });
  private client?: KoreroClient;
  private connecting?: Promise<void>;
  private retryTimer?: ReturnType<typeof setTimeout>;
  private stopped = false;
  private online = false;
  private wantVoice = true;
  private joinedChannel: string | null = null;
  /** The channel the bot belongs to and takes commands from, kept across leaves and reconnects. */
  private home: string | null = null;
  /** The channel whose chat the current client follows; following belongs to a connection, so it resets with each one. */
  private following: string | null = null;

  constructor(settings: ConnectionSettings, identity: IdentityRecord, adapter: SendOnlyMediaAdapter, options: SessionOptions, logger: Logger,
    factory: ClientFactory = (origin, sessionOptions) => new KoreroClient(origin, sessionOptions)) {
    super();
    this.settings = settings;
    this.identity = identity;
    this.adapter = adapter;
    this.options = options;
    this.logger = logger;
    this.factory = factory;
  }

  get isOnline() { return this.online; }
  get snapshot() { return this.online ? this.client?.state.snapshot ?? null : null; }
  get accountId() { return this.snapshot?.account.id; }
  get channelId() { return this.joinedChannel; }
  get inVoice() { return this.joinedChannel !== null; }
  get wantsVoice() { return this.wantVoice; }
  get homeChannelId() { return this.home; }

  channelName(id: string | null = this.home) {
    return this.snapshot?.channels.find((channel) => channel.id === id)?.name ?? "the voice channel";
  }

  /** Connects, retrying with backoff. Resolves after the first successful sign-in; rejects only on a fatal error. */
  start() {
    return new Promise<void>((resolve, reject) => {
      const attempt = () => {
        if (this.stopped) return resolve();
        this.connecting = this.connect().then(() => {
          this.backoff.reset();
          resolve();
        }, (error: unknown) => {
          const fatal = this.settings.fatalError?.();
          if (fatal || isFatal(error)) {
            reject(fatal ?? error);
            return;
          }
          const delay = this.backoff.next();
          this.logger.warn("Could not connect to Korero; retrying", { error: errorMessage(error), retryInSeconds: Math.round(delay / 1000) });
          this.retryTimer = setTimeout(attempt, delay);
        }).finally(() => { this.connecting = undefined; });
      };
      attempt();
    });
  }

  private async connect() {
    const client = this.factory(this.settings.origin, { ...this.options, media: this.adapter });
    this.client = client;
    this.following = null;
    client.on("messageCreate", (message) => {
      if (client !== this.client || !this.home || message.channel.id !== this.home) return;
      if (message.senderId === client.state.snapshot?.account.id) return;
      this.emit("command", message);
    });
    client.on("state", (state) => this.onState(client, state));
    try {
      await this.authenticate(client);
      if (this.stopped || client !== this.client) throw new Error("Stopped while connecting.");
      const snapshot = client.state.snapshot!;
      await this.identity.remember(snapshot.account.id, this.settings.origin);
      this.online = true;
      this.joinedChannel = snapshot.channelId;
      this.logger.info("Connected to Korero", { accountId: snapshot.account.id, displayName: snapshot.account.displayName });
      this.emit("online", snapshot);
      if (this.wantVoice) {
        await this.join().catch((error: unknown) => this.logger.warn("Could not join a channel", { error: errorMessage(error) }));
      } else if (this.home) {
        await this.follow(this.home);
      }
    } catch (error) {
      if (client === this.client) this.client = undefined;
      await client.disconnect().catch(() => {});
      throw error;
    }
  }

  /** Logs in with the stored identity, registering it first if the server does not know it. */
  private async authenticate(client: KoreroClient) {
    const { deviceName, displayName, invitation, serverPassword } = this.settings;
    const identity = this.identity.identity;
    const login: IdentityAction = { operation: "login", ...(serverPassword ? { password: serverPassword } : {}) };
    try {
      await client.connect({ identity, deviceName, action: login });
      return;
    } catch (error) {
      if (codeOf(error) === "CONFLICT") throw new SetupError("The server password is wrong or missing. Set KORERO_SERVER_PASSWORD.");
      if (codeOf(error) !== "NOT_FOUND") throw error;
    }
    this.logger.info("Registering the bot account", { displayName });
    const register: IdentityAction = { operation: "register", displayName,
      ...(invitation ? { invitation } : {}), ...(serverPassword ? { password: serverPassword } : {}) };
    // A failed login leaves the client signed out and reusable.
    try {
      await client.connect({ identity, deviceName, action: register });
    } catch (error) {
      throw registrationProblem(error);
    }
  }

  private onState(client: KoreroClient, state: VoiceState) {
    if (client !== this.client) return;
    if (state.phase === "online" && state.snapshot) {
      const channelId = state.snapshot.channelId;
      if (channelId !== this.joinedChannel) {
        this.joinedChannel = channelId;
        if (channelId && (channelId !== this.home || channelId !== this.following)) this.setHome(channelId);
        this.emit("channel", channelId);
      }
      return;
    }
    if (state.phase === "error" && this.online) this.dropped(state.error ?? "The server connection closed.");
  }

  private dropped(reason: string) {
    const client = this.client;
    this.client = undefined;
    this.online = false;
    this.joinedChannel = null;
    this.logger.warn("Disconnected from Korero", { reason });
    this.emit("channel", null);
    this.emit("offline", reason);
    // Revoke the old device session; the next login creates a new one.
    void client?.disconnect().catch(() => {});
    if (this.stopped) return;
    const delay = this.backoff.next();
    clearTimeout(this.retryTimer);
    this.retryTimer = setTimeout(() => {
      void this.start().catch((error: unknown) => {
        this.logger.error("Giving up reconnecting", { error: errorMessage(error) });
        this.emit("fatal", error instanceof Error ? error : new Error(errorMessage(error)));
      });
    }, delay);
  }

  /** Makes a channel the bot's home and follows its chat, so commands keep arriving even when not joined. */
  private setHome(channelId: string) {
    this.home = channelId;
    this.logger.info("Listening for commands", { channelId, channel: this.channelName(channelId) });
    void this.follow(channelId);
  }

  private async follow(channelId: string) {
    this.following = channelId;
    await this.client?.channel(channelId).follow().catch((error: unknown) => {
      if (this.following === channelId) this.following = null;
      // Following needs the text permission; the joined channel's chat is delivered regardless.
      this.logger.warn("Could not follow the channel's chat", { error: errorMessage(error) });
    });
  }

  /**
   * Joins the home channel, or on first start the preferred or first accessible channel, and keeps rejoining
   * after reconnects until `leave`. If the home channel has gone, it falls back to the first accessible one.
   */
  async join() {
    this.wantVoice = true;
    const client = this.client;
    const snapshot = this.snapshot;
    if (!client || !snapshot) throw new Error("The bot is not connected to the server right now.");
    if (client.channelId) {
      await this.wake();
      return;
    }
    const { preferredChannelId, preferredChannelPassword } = this.settings;
    const candidates = channelCandidates(snapshot, this.home ?? preferredChannelId,
      this.home && this.home !== preferredChannelId ? undefined : preferredChannelPassword);
    if (!candidates.length) throw new Error("There is no channel I'm allowed to join.");
    let lastError: unknown;
    for (const channel of candidates) {
      const password = channel.id === preferredChannelId ? preferredChannelPassword : undefined;
      try {
        await client.channel(channel.id).join(password);
        this.logger.info("Joined a channel", { channelId: channel.id, channel: channel.name });
        // AFK outlives leaving a channel, so a bot that idled out of its last one would otherwise rejoin silenced.
        await this.wake();
        return;
      } catch (error) {
        if (client !== this.client) throw error;
        lastError = error;
        this.logger.debug("Could not join a channel; trying the next", { channel: channel.name, error: errorMessage(error) });
      }
    }
    throw new Error(`I couldn't join any channel (${errorMessage(lastError)}).`);
  }

  /**
   * Clears the bot's own AFK, deafen and mute. The server marks a voice connection that has been quiet for its AFK
   * timeout as AFK, which shows as deafened and stops its audio, so an idle bot ends up deafened; a command means
   * someone wants it again. Moderator mutes and deafens are not the bot's to lift and stay in place.
   * Never throws: a failure is logged, and the voice status still reports why the bot cannot play.
   */
  async wake() {
    const client = this.client;
    const snapshot = this.snapshot;
    if (!client || !snapshot) return;
    const self = selfMember(snapshot);
    if (!self || !(self.afk || self.deafened || self.muted)) return;
    try {
      await client.setPresence({ afk: false, deafened: false, muted: false });
      this.logger.info("Cleared AFK/deafen to take a command", { afk: Boolean(self.afk), deafened: self.deafened, muted: self.muted });
    } catch (error) {
      this.logger.warn("Could not undeafen", { error: errorMessage(error) });
    }
  }

  /** Leaves voice but stays in the channel's chat, so it can be called back with a command. */
  async leave() {
    this.wantVoice = false;
    const client = this.client;
    if (client && this.online && client.channelId) await client.leaveChannel();
  }

  /**
   * Posts to the bot's channel and resolves to the message's ID, or null when it was not sent. Drops the message if
   * offline: stale notices are worse than none.
   */
  async send(content: Content): Promise<string | null> {
    const client = this.client;
    if (!client || !this.online) {
      this.logger.debug("Dropped a chat message while offline");
      return null;
    }
    if (!this.home) {
      this.logger.debug("Dropped a chat message: not in a channel yet");
      return null;
    }
    try {
      const { messageId } = await client.channel(this.home).send(fit(content, maxMessageLength));
      return messageId;
    } catch (error) {
      this.logger.warn("Could not send a chat message", { error: errorMessage(error) });
      return null;
    }
  }

  /** Replaces one of the bot's messages. Resolves to whether it worked. */
  async edit(messageId: string, content: Content) {
    const client = this.client;
    if (!client || !this.online) return false;
    const { text, html, mentions } = fit(content, maxMessageLength);
    try {
      // Passing no mentions would keep the old ones; an empty list clears them.
      await client.editMessage(messageId, text, html, mentions ?? { accounts: [] });
      return true;
    } catch (error) {
      this.logger.warn("Could not edit a chat message", { error: errorMessage(error) });
      return false;
    }
  }

  async stop() {
    this.stopped = true;
    clearTimeout(this.retryTimer);
    await this.connecting?.catch(() => {});
    const client = this.client;
    this.client = undefined;
    this.online = false;
    if (client) {
      await client.leaveChannel().catch(() => {});
      await client.disconnect().catch(() => {});
    }
  }
}
