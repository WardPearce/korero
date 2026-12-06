import { EventEmitter } from "node:events";
import { KoreroClient, type ChannelMessage, type IdentityAction, type SessionOptions, type Snapshot, type VoiceState } from "korero-chat";
import { Backoff } from "../utils/limits.ts";
import { errorMessage, type Logger } from "../utils/logger.ts";
import type { SendOnlyMediaAdapter } from "../voice/media-adapter.ts";
import type { IdentityRecord } from "./identity.ts";

export interface ConnectionSettings {
  origin: string;
  displayName: string;
  deviceName: string;
  invitation?: string;
  serverPassword?: string;
  commandChannelId: string;
  voiceChannelId: string;
  voicePassword?: string;
}

export interface ConnectionEvents {
  online: [Snapshot];
  offline: [string];
  /** A live message in the command channel from someone other than the bot. */
  command: [ChannelMessage];
  /** The channel this connection is joined to changed, including moves by moderators. */
  channel: [string | null];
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
 * One signed-in connection to the Korero server that survives drops.
 *
 * The SDK client is single-use: once its socket closes it cannot reconnect. This class replaces it with a fresh client,
 * logs in again with the same identity, re-follows the command channel and, if the bot was in voice, rejoins.
 * Only one client exists at a time, so there is never more than one connection or audio producer.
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
  private wantVoice = false;
  private joinedChannel: string | null = null;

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
  get inVoice() { return this.joinedChannel === this.settings.voiceChannelId; }
  get wantsVoice() { return this.wantVoice; }

  channelName(id: string) {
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
          if (isFatal(error)) {
            reject(error);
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
    client.on("messageCreate", (message) => {
      if (client !== this.client || message.channel.id !== this.settings.commandChannelId) return;
      if (message.senderId === client.state.snapshot?.account.id) return;
      this.emit("command", message);
    });
    client.on("state", (state) => this.onState(client, state));
    try {
      await this.authenticate(client);
      if (this.stopped || client !== this.client) throw new Error("Stopped while connecting.");
      const snapshot = client.state.snapshot!;
      await this.identity.remember(snapshot.account.id, this.settings.origin);
      await client.channel(this.settings.commandChannelId).follow().catch((error: unknown) => {
        // Following needs canChat; the joined channel's chat is delivered regardless.
        this.logger.warn("Could not follow the command channel", { error: errorMessage(error) });
      });
      this.online = true;
      this.joinedChannel = snapshot.channelId;
      this.logger.info("Connected to Korero", { accountId: snapshot.account.id, displayName: snapshot.account.displayName });
      this.emit("online", snapshot);
      if (this.wantVoice) await this.join().catch((error: unknown) => this.logger.warn("Could not rejoin voice", { error: errorMessage(error) }));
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
      void this.start().catch((error: unknown) => this.logger.error("Giving up reconnecting", { error: errorMessage(error) }));
    }, delay);
  }

  /** Joins the configured voice channel and keeps rejoining it after reconnects until `leave`. */
  async join() {
    this.wantVoice = true;
    const client = this.client;
    if (!client || !this.online) throw new Error("The bot is not connected to the server right now.");
    if (client.channelId === this.settings.voiceChannelId) return;
    await client.channel(this.settings.voiceChannelId).join(this.settings.voicePassword);
  }

  async leave() {
    this.wantVoice = false;
    const client = this.client;
    if (client && this.online && client.channelId) await client.leaveChannel();
  }

  /** Posts to the command channel. Drops the message if offline: stale notices are worse than none. */
  send(text: string) {
    const client = this.client;
    if (!client || !this.online) {
      this.logger.debug("Dropped a chat message while offline");
      return;
    }
    const body = text.length > maxMessageLength ? `${text.slice(0, maxMessageLength - 1)}…` : text;
    client.channel(this.settings.commandChannelId).send(body)
      .catch((error: unknown) => this.logger.warn("Could not send a chat message", { error: errorMessage(error) }));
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
