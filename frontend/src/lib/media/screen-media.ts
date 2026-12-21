import { t } from "#lib/i18n";
import type { Consumer, ConsumerOptions, Device, Producer, RtpCapabilities, Transport, TransportOptions } from "mediasoup-client/types";
import { browserSessions } from "../connection/browser-session";
import { desktopApp, type ScreenShare } from "../connection/client";
import { call, screenAudioNeedsEchoCancellation, supportsScreenSourceAudio } from "../connection/platform";
import { channelEncryption, type ChannelEncryption } from "./e2ee/channel-encryption";
import { sendVideoCodec } from "./screen-share-settings";
import { screenShareSettings } from "./screen-share-settings.svelte";

type ScreenCapabilities = RtpCapabilities & { iceServers: RTCIceServer[] };
export type VideoSource = "screen" | "camera";
export type MediaRequest = <T>(kind: string, payload: Record<string, unknown>) => Promise<T>;
export const supportsWebRtc = () => typeof globalThis.RTCPeerConnection === "function";
export interface ScreenSettings {
  resolution: number | null;
  frameRate: number;
  videoBitrate: number;
  audio: boolean;
  audioBitrate: number;
}

export interface ScreenSubscription {
  stream: Promise<MediaStream>;
  setAudioProducer: (producerId?: string) => void;
  close: () => Promise<void>;
}

const callCaptureEvent = "korero:call-display-capture";
let callCaptureId = 0;

function captureFromCallPopup(select: () => Promise<MediaStream>) {
  const id = ++callCaptureId;
  return new Promise<MediaStream>((resolve, reject) => {
    let started = false;
    const start = (event: Event) => {
      if ((event as CustomEvent<number>).detail !== id) return;
      started = true;
      window.removeEventListener(callCaptureEvent, start);
      resolve(select());
    };
    window.addEventListener(callCaptureEvent, start);
    void call("call_capture_gesture", { id }).then(() => {
      if (!started) throw new Error(t("screen.share.sourcePickerFailed"));
    }).catch((error) => {
      window.removeEventListener(callCaptureEvent, start);
      reject(error);
    });
  });
}

export async function chooseScreen(audio: boolean, fromCallPopup = false) {
  const desktop = desktopApp();
  const shareAudio = audio && supportsScreenSourceAudio();
  // Windows 10 loopback cannot exclude Korero's playback, so cancel it against the call audio instead.
  const echoCancellation = desktop && shareAudio && screenAudioNeedsEchoCancellation();
  const options = {
    video: true,
    audio: shareAudio
      ? { echoCancellation, autoGainControl: false, noiseSuppression: false, restrictOwnAudio: true } : false,
    ...(!desktop && shareAudio && { selfBrowserSurface: "exclude", systemAudio: "exclude", windowAudio: "exclude" }),
  };
  const select = async () => navigator.mediaDevices.getDisplayMedia(options);
  const stream = await (fromCallPopup ? captureFromCallPopup(select) : select());
  const tabAudio = !desktop && stream.getVideoTracks()[0]?.getSettings().displaySurface === "browser";
  for (const track of stream.getAudioTracks()) {
    const settings: MediaTrackSettings & { restrictOwnAudio?: boolean } = track.getSettings();
    // Older capture implementations can ignore the picker hints or the audio constraints.
    // Keep desktop loopback only when Chromium confirms it removes the call audio.
    const filtered = settings.restrictOwnAudio === true || (echoCancellation && settings.echoCancellation === true);
    if (shareAudio && (tabAudio || (desktop && filtered))) continue;
    stream.removeTrack(track);
    track.stop();
  }
  return stream;
}

export class ScreenMedia {
  private transport?: Transport;
  private opening?: Promise<{ id: string }>;
  private receiving?: Promise<{ device: Device; transport: Transport; encryption?: ChannelEncryption }>;
  private videoProducer?: Producer;
  private audioProducer?: Producer;
  private closed = false;
  private sendEncryption?: ChannelEncryption;

  constructor(
    private readonly connectionId: string,
    private readonly channelId: string,
    private readonly failed: (message: string) => void,
    private readonly source: VideoSource = "screen",
    /** The channel is end-to-end encrypted, so every frame goes through the voice session's encryption. */
    private readonly e2ee = false,
  ) {}

  /** The voice session's encryption in an E2EE channel. Throws rather than send clear media if it isn't running. */
  private encryption() {
    if (!this.e2ee) return undefined;
    const encryption = channelEncryption(this.connectionId);
    if (!encryption) throw new Error(t("errors.voiceEncryptionUnavailable"));
    return encryption;
  }

  private request<T>(kind: string, payload: Record<string, unknown>) {
    const { connectionId, channelId } = this;
    return browserSessions.screenRequest<T>(connectionId, channelId, kind, payload);
  }

  private checkOpen() {
    if (this.closed) throw new Error(this.source === "camera" ? t("errors.cameraEnded") : t("errors.screenEnded"));
  }

  private async connect(direction: "send" | "receive") {
    if (!supportsWebRtc()) throw new Error(t("errors.noWebRtc"));
    const encryption = this.encryption();
    const { Device } = await import("mediasoup-client");
    this.checkOpen();
    const { iceServers, ...routerRtpCapabilities } = await this.request<ScreenCapabilities>("media.capabilities", { kind: "video" });
    const device = await Device.factory();
    await device.load({ routerRtpCapabilities });
    this.checkOpen();

    const opening = this.request<TransportOptions>("media.transport.create", {
      direction, kind: "video", ...(this.source === "camera" ? { videoSource: "camera" } : {}),
    });
    this.opening = opening;
    const options = await opening;
    try {
      this.checkOpen();
      const settings = { ...options, iceServers, additionalSettings: encryption?.transportSettings() };
      const transport = direction === "send" ? device.createSendTransport(settings) : device.createRecvTransport(settings);
      this.transport = transport;
      transport.on("connect", ({ dtlsParameters }, accept, reject) => {
        void this.request("media.transport.connect", { transportId: transport.id, dtlsParameters })
          .then(() => accept(), (error) => reject(error));
      });
      transport.on("connectionstatechange", (state) => {
        if (!this.closed && state === "failed") this.failed(t(this.source === "camera" ? "errors.cameraConnectionFailed" : "errors.screenConnectionFailed"));
      });
      return { device, transport, encryption };
    } catch (error) {
      if (!this.closed) await this.closeTransport(options.id);
      throw error;
    }
  }

  private async configureVideo(stream: MediaStream, settings: ScreenSettings) {
    const track = stream.getVideoTracks()[0];
    if (!track || track.readyState === "ended") throw new Error(t("errors.videoEnded"));
    track.contentHint = this.source === "screen" && settings.frameRate < 30 ? "detail" : "motion";
    await track.applyConstraints({
      ...(settings.resolution ? { height: { max: settings.resolution } } : {}),
      frameRate: { max: settings.frameRate },
    });
    this.checkOpen();
    if (track.readyState !== "live") throw new Error(t("errors.videoEnded"));
    return track;
  }

  async share(stream: MediaStream, settings: ScreenSettings) {
    const track = await this.configureVideo(stream, settings);
    const { device, transport, encryption } = await this.connect("send");
    if (!device.canProduce("video")) throw new Error(t("errors.noVideoCodec"));
    const codec = sendVideoCodec(device.sendRtpCapabilities.codecs, screenShareSettings.value.codec, Boolean(encryption));
    if (encryption && !codec) throw new Error(t("errors.noVideoCodec"));
    this.sendEncryption = encryption;
    transport.on("produce", ({ kind, rtpParameters }, accept, reject) => {
      void this.request<{ id: string }>("media.producer.create", { transportId: transport.id, kind, rtpParameters })
        .then(accept, reject);
    });
    await this.updateAudio(transport, stream, settings);
    const producer = await this.produce(transport, "video", {
      track, stopTracks: false, encodings: [{ maxBitrate: settings.videoBitrate }], ...(codec && { codec }),
    });
    this.checkOpen();
    this.videoProducer = producer;
    return producer.id;
  }

  async updateShare(stream: MediaStream, settings: ScreenSettings) {
    const video = this.videoProducer;
    const transport = this.transport;
    if (!video || !transport) throw new Error(t("errors.screenConnecting"));
    const track = await this.configureVideo(stream, settings);
    await video.setRtpEncodingParameters({ maxBitrate: settings.videoBitrate });
    if (video.track !== track) await video.replaceTrack({ track });
    await this.updateAudio(transport, stream, settings);
    this.checkOpen();
  }

  private async updateAudio(transport: Transport, stream: MediaStream, settings: ScreenSettings) {
    const track = settings.audio ? stream.getAudioTracks().find((entry) => entry.readyState === "live") : undefined;
    const current = this.audioProducer;
    if (!track) {
      if (current) await this.closeAudio(current);
    } else if (current) {
      await current.setRtpEncodingParameters({ maxBitrate: settings.audioBitrate });
      if (current.track !== track) await current.replaceTrack({ track });
    } else {
      const producer = await this.produce(transport, "audio", {
        track, stopTracks: false,
        codecOptions: { opusStereo: true, opusMaxAverageBitrate: 320000 },
        encodings: [{ maxBitrate: settings.audioBitrate }],
      });
      this.audioProducer = producer;
      producer.on("trackended", () => { void this.closeAudio(producer); });
    }
  }

  /** Produces a track, encrypting it from before negotiation when the channel is end-to-end encrypted. */
  private async produce(transport: Transport, kind: "audio" | "video", options: Parameters<Transport["produce"]>[0]) {
    const encryption = this.sendEncryption;
    let encrypted = false;
    const producer = await transport.produce({
      ...options,
      ...(encryption && { onRtpSender: (sender: RTCRtpSender) => { encryption.attachSender(sender, kind); encrypted = true; } }),
    });
    if (encryption && !encrypted) {
      producer.close();
      await this.request("media.producer.close", { producerId: producer.id }).catch(() => {});
      throw new Error(t("errors.voiceEncryptionUnavailable"));
    }
    return producer;
  }

  private async closeAudio(producer: Producer) {
    if (this.audioProducer !== producer) return;
    this.audioProducer = undefined;
    producer.close();
    await this.request("media.producer.close", { producerId: producer.id }).catch(() => {});
  }

  watch(share: ScreenShare): ScreenSubscription {
    const cancellation = new AbortController();
    const consumers = new Map<string, Consumer | undefined>();
    const checkOpen = () => {
      cancellation.signal.throwIfAborted();
      this.checkOpen();
    };

    const closeConsumer = async (id: string) => {
      consumers.get(id)?.close();
      consumers.delete(id);
      if (!this.closed) await this.request("media.consumer.close", { consumerId: id }).catch(() => {});
    };

    this.receiving ??= this.connect("receive").catch((error: unknown) => {
      this.receiving = undefined;
      throw error;
    });
    const receiving = this.receiving;
    const subscribe = async (producerId: string) => {
      const { device, transport, encryption } = await receiving;
      checkOpen();
      const options = await this.request<ConsumerOptions>("media.consumer.create", {
        transportId: transport.id, producerId, rtpCapabilities: device.recvRtpCapabilities,
      }).catch((error: unknown) => {
        // The sender uses a codec this browser cannot decode, such as H.264 on some Linux Chromium builds.
        throw (error as { code?: string }).code === "CODEC_UNSUPPORTED" ? new Error(t("errors.videoCodecUnsupported")) : error;
      });
      consumers.set(options.id, undefined);
      try {
        checkOpen();
        let encrypted = false;
        const consumer = await transport.consume({
          ...options,
          ...(encryption && { onRtpReceiver: (receiver: RTCRtpReceiver) => {
            encryption.attachReceiver(receiver, options.kind, share.connectionId);
            encrypted = true;
          } }),
        });
        consumers.set(consumer.id, consumer);
        checkOpen();
        if (encryption && !encrypted) throw new Error(t("errors.voiceEncryptionUnavailable"));
        await this.request("media.consumer.resume", { consumerId: consumer.id });
        checkOpen();
        return consumer;
      } catch (error) {
        await closeConsumer(options.id);
        throw error;
      }
    };
    const stream = subscribe(share.producerId).then(({ track }) => new MediaStream([track]));
    let currentAudio: Consumer | undefined;
    let desiredAudio: string | undefined;
    let audioUpdates = Promise.resolve();
    const setAudioProducer = (producerId?: string) => {
      if (producerId === desiredAudio || cancellation.signal.aborted) return;
      desiredAudio = producerId;
      audioUpdates = audioUpdates.then(async () => {
        const result = await stream;
        checkOpen();
        if (producerId !== desiredAudio || producerId === currentAudio?.producerId) return;
        if (currentAudio) {
          result.removeTrack(currentAudio.track);
          await closeConsumer(currentAudio.id);
          currentAudio = undefined;
        }
        if (!producerId || producerId !== desiredAudio) return;
        const audio = await subscribe(producerId);
        if (producerId === desiredAudio && !cancellation.signal.aborted) {
          currentAudio = audio;
          result.addTrack(audio.track);
        } else await closeConsumer(audio.id);
      }).catch(() => {});
    };
    setAudioProducer(share.audioProducerId);
    return {
      stream,
      setAudioProducer,
      close: async () => {
        cancellation.abort();
        for (const consumer of consumers.values()) consumer?.close();
        await stream.catch(() => {});
        await audioUpdates;
        await Promise.all([...consumers.keys()].map(closeConsumer));
      },
    };
  }

  private async closeTransport(transportId: string) {
    await this.request("media.transport.close", { transportId }).catch(() => {});
  }

  async close() {
    if (this.closed) return;
    this.closed = true;
    this.transport?.close();
    const options = await this.opening?.catch(() => undefined);
    if (options) await this.closeTransport(options.id);
  }
}
