import type { SessionMedia, SessionMediaAdapter, Snapshot, VoiceState } from "korero-chat";
import { Device } from "mediasoup-client";
import type { Producer, RtpCapabilities, Transport, TransportOptions } from "mediasoup-client/types";
import { errorMessage, type Logger } from "../utils/logger.ts";
import { webrtc, type AudioData, type NativeAudioSource } from "./wrtc.ts";

type Request = <T>(type: string, payload: unknown) => Promise<T>;

/** Why the server would refuse audio from this connection, read from the latest snapshot. */
export type SpeakBlock = "muted" | "adminMuted" | "deafened" | "adminDeafened" | "afk" | "talkPower" | "notMember" | "otherChannel";

export interface VoiceStatus {
  channelId: string | null;
  /** True once a producer is live on the server. */
  publishing: boolean;
  blocked: SpeakBlock | null;
  error: string | null;
}

/** Audio frames from the player end up here; the same source feeds every track the adapter publishes. */
export class AudioOutput {
  private source?: NativeAudioSource;

  private get native() {
    this.source ??= new (webrtc().nonstandard.RTCAudioSource)();
    return this.source;
  }

  onData(data: AudioData) {
    this.native.onData(data);
  }

  createTrack() {
    return this.native.createTrack();
  }
}

export function speakBlock(snapshot: Snapshot, connectionId: string): SpeakBlock | null {
  const member = snapshot.members.find((entry) => entry.connectionId === connectionId);
  if (!member) return "notMember";
  if (member.afk) return "afk";
  if (member.adminDeafened) return "adminDeafened";
  if (member.deafened) return "deafened";
  if (member.adminMuted) return "adminMuted";
  if (member.muted) return "muted";
  if (member.canTalk === false) return "talkPower";
  return null;
}

export interface RetryPolicy {
  initialMs: number;
  maxMs: number;
}

/**
 * A send-only voice connection for one joined channel.
 *
 * It follows the frontend's sequence: `media.capabilities` → `media.transport.create` → `media.transport.connect`
 * (from the transport's DTLS `connect` event) → `media.producer.create` (from `produce`). Every await is followed by a
 * generation check, so a slow server reply after a leave or restart closes what it created instead of leaking it.
 */
export class SendOnlyVoice implements SessionMedia {
  private generation = 0;
  private closed = false;
  private canSend = false;
  private blocked: SpeakBlock | null = "notMember";
  private bitrate = 64_000;
  private sendError: string | null = null;
  private device?: Promise<{ device: Device; iceServers?: RTCIceServer[] }>;
  private transport?: Transport;
  private producer?: Producer;
  private track?: MediaStreamTrack;
  private publishing = false;
  private sending: Promise<void> = Promise.resolve();
  private retryTimer?: ReturnType<typeof setTimeout>;
  private failures = 0;

  readonly channelId: string;
  readonly connectionId: string;
  private readonly request: Request;
  private readonly changed: () => void;
  private readonly output: AudioOutput;
  private readonly logger: Logger;
  private readonly retry: RetryPolicy;
  /** False for channels the bot must not publish in, such as one a moderator moved it to. */
  private readonly allowed: boolean;

  constructor(channelId: string, connectionId: string, request: Request, changed: () => void, output: AudioOutput, logger: Logger,
    retry: RetryPolicy = { initialMs: 1000, maxMs: 30_000 }, allowed = true) {
    this.allowed = allowed;
    this.channelId = channelId;
    this.connectionId = connectionId;
    this.request = request;
    this.changed = changed;
    this.output = output;
    this.logger = logger;
    this.retry = retry;
  }

  get voice(): VoiceState["voice"] {
    if (this.sendError) return "error";
    if (this.blocked === "deafened" || this.blocked === "adminDeafened" || this.blocked === "afk") return "deafened";
    if (!this.canSend) return "muted";
    return this.publishing ? "active" : "idle";
  }

  get error() { return this.sendError; }

  get status(): VoiceStatus {
    return { channelId: this.channelId, publishing: this.publishing, blocked: this.blocked, error: this.sendError };
  }

  update(snapshot: Snapshot) {
    if (this.closed) return;
    const blocked = this.allowed ? speakBlock(snapshot, this.connectionId) : "otherChannel";
    const send = blocked === null;
    const bitrate = snapshot.channels.find(({ id }) => id === this.channelId)?.audioBitrate ?? snapshot.targetAudioBitrate ?? 64_000;
    const bitrateChanged = bitrate !== this.bitrate;
    this.bitrate = bitrate;
    const blockChanged = blocked !== this.blocked;
    this.blocked = blocked;
    if (send !== this.canSend) {
      this.canSend = send;
      this.failures = 0;
      this.restartSending();
    } else if (send && bitrateChanged) {
      this.updateBitrate();
    }
    if (blockChanged) this.changed();
  }

  event(type: string, payload: unknown) {
    const event = (payload ?? {}) as { channelId?: string; transportId?: string; producerId?: string };
    if (event.channelId && event.channelId !== this.channelId) return;
    if (type === "media.reset") {
      this.logger.warn("Server reset voice media; republishing", { channelId: this.channelId });
      this.device = undefined;
      this.restartSending();
    } else if (type === "media.transportFailed" && event.transportId && event.transportId === this.transport?.id) {
      this.fail("The voice transport failed.");
    } else if (type === "media.producerClosed" && event.producerId && event.producerId === this.producer?.id && this.canSend) {
      // Usually a mute, deafen or talk-power change whose member update is still on its way. Give that update a
      // moment to arrive; if speaking is still allowed afterwards, republish.
      this.generation++;
      void this.stopSending();
      this.logger.info("The server closed the audio producer", { channelId: this.channelId });
      clearTimeout(this.retryTimer);
      this.retryTimer = setTimeout(() => {
        if (!this.closed && this.canSend && !this.publishing) this.restartSending();
      }, this.retry.initialMs);
    }
  }

  setVolume() {
    // Send-only: there are no remote streams to adjust.
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    clearTimeout(this.retryTimer);
    this.generation++;
    void this.stopSending();
  }

  private async load() {
    webrtc();
    const { iceServers, ...routerRtpCapabilities } =
      await this.request<RtpCapabilities & { iceServers?: RTCIceServer[] }>("media.capabilities", { kind: "video" });
    const device = await Device.factory({ handlerName: "Chrome111" });
    await device.load({ routerRtpCapabilities });
    if (!device.canProduce("audio")) throw new Error("The server's router cannot receive Opus audio from this client.");
    return { device, iceServers };
  }

  private restartSending() {
    clearTimeout(this.retryTimer);
    const generation = ++this.generation;
    const current = () => !this.closed && this.canSend && generation === this.generation;
    const stopping = this.stopSending();
    if (this.sendError) {
      this.sendError = null;
      this.changed();
    }
    this.sending = this.sending.then(async () => {
      await stopping;
      if (!current()) return;
      const loading = this.device ??= this.load();
      const { device, iceServers } = await loading.catch((error: unknown) => {
        if (this.device === loading) this.device = undefined;
        throw error;
      });
      if (!current()) return;
      const options = await this.request<TransportOptions>("media.transport.create", { direction: "send" });
      if (!current()) {
        await this.closeServerTransport(options.id);
        return;
      }
      let transport: Transport;
      try {
        transport = device.createSendTransport({ ...options, ...(iceServers ? { iceServers } : {}) });
      } catch (error) {
        await this.closeServerTransport(options.id);
        throw error;
      }
      this.transport = transport;
      transport.on("connect", ({ dtlsParameters }, accept, reject) => {
        this.request("media.transport.connect", { transportId: transport.id, dtlsParameters }).then(() => accept(), reject);
      });
      transport.on("produce", ({ kind, rtpParameters }, accept, reject) => {
        this.request<{ id: string }>("media.producer.create", { transportId: transport.id, kind, rtpParameters }).then(accept, reject);
      });
      transport.on("connectionstatechange", (state) => {
        this.logger.debug("Send transport state", { state });
        if (state === "connected" && current()) this.failures = 0;
        if (state === "failed" && current()) this.fail("The voice connection failed (ICE/DTLS).");
      });
      const track = this.output.createTrack();
      this.track = track;
      const producer = await transport.produce({
        track,
        stopTracks: false,
        encodings: [{ maxBitrate: this.bitrate }],
        codecOptions: { opusStereo: false, opusDtx: false, opusFec: true, opusMaxAverageBitrate: this.bitrate, opusPtime: 20 },
      });
      if (!current()) {
        producer.close();
        return;
      }
      this.producer = producer;
      this.publishing = true;
      this.logger.info("Publishing audio", { channelId: this.channelId, producerId: producer.id, bitrate: this.bitrate });
      this.changed();
    }).catch((error: unknown) => {
      if (current()) this.fail(errorMessage(error));
    });
  }

  private updateBitrate() {
    const generation = this.generation;
    this.sending = this.sending.then(async () => {
      const sender = this.producer?.rtpSender;
      if (generation !== this.generation || !sender) return;
      const parameters = sender.getParameters();
      const encoding = parameters.encodings[0];
      if (!encoding || encoding.maxBitrate === this.bitrate) return;
      encoding.maxBitrate = this.bitrate;
      await sender.setParameters(parameters);
    }).catch((error: unknown) => this.logger.warn("Could not update the audio bitrate", { error }));
  }

  private closeServerTransport(transportId: string) {
    return this.request<void>("media.transport.close", { transportId }).catch(() => {});
  }

  private async stopSending() {
    const { producer, transport, track } = this;
    this.producer = undefined;
    this.transport = undefined;
    this.track = undefined;
    const wasPublishing = this.publishing;
    this.publishing = false;
    if (producer && !producer.closed) {
      producer.close();
      await this.request<void>("media.producer.close", { producerId: producer.id }).catch(() => {});
    }
    track?.stop();
    if (transport) {
      transport.close();
      await this.closeServerTransport(transport.id);
    }
    if (wasPublishing && !this.closed) this.changed();
  }

  /** Tears down the current attempt and, while speaking is still allowed, tries again with backoff. */
  private fail(message: string) {
    this.logger.warn("Voice publishing failed", { channelId: this.channelId, error: message });
    this.generation++;
    this.sendError = message;
    void this.stopSending();
    this.changed();
    if (this.closed || !this.canSend) return;
    const delay = Math.min(this.retry.maxMs, this.retry.initialMs * 2 ** this.failures++);
    clearTimeout(this.retryTimer);
    this.retryTimer = setTimeout(() => {
      if (!this.closed && this.canSend) this.restartSending();
    }, delay);
  }
}

export interface MediaAdapterHooks {
  /** Called whenever the voice session opens, closes or changes state. */
  status?: (status: VoiceStatus) => void;
  /** Channels the bot may publish in. Others get a session that never sends. Defaults to any channel. */
  allowChannel?: (channelId: string) => boolean;
}

/** The SDK media adapter for a bot that only publishes audio. */
export class SendOnlyMediaAdapter implements SessionMediaAdapter {
  private session?: SendOnlyVoice;

  readonly output: AudioOutput;
  private readonly logger: Logger;
  private readonly hooks: MediaAdapterHooks;
  private readonly retry: RetryPolicy | undefined;

  constructor(output: AudioOutput, logger: Logger, hooks: MediaAdapterHooks = {}, retry?: RetryPolicy) {
    this.output = output;
    this.logger = logger;
    this.hooks = hooks;
    this.retry = retry;
  }

  get current() { return this.session; }

  get status(): VoiceStatus {
    return this.session?.status ?? { channelId: null, publishing: false, blocked: null, error: null };
  }

  resume() {
    // No local audio output to unlock.
  }

  open(channelId: string, connectionId: string, request: Request, onChange: () => void): SessionMedia {
    const session: SendOnlyVoice = new SendOnlyVoice(channelId, connectionId, request, () => {
      onChange();
      if (this.session === session) this.hooks.status?.(session.status);
    }, this.output, this.logger, this.retry, this.hooks.allowChannel?.(channelId) ?? true);
    this.session = session;
    return session;
  }

  stop() {
    this.session = undefined;
    this.hooks.status?.(this.status);
  }
}
