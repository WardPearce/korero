import { Channel } from "@tauri-apps/api/core";
import type { ScreenShare } from "korero-chat/source";
import type { ConsumerOptions, DtlsParameters, RtpCapabilities, RtpParameters } from "mediasoup-client/types";
import { t } from "#lib/i18n";
import { browserSessions } from "../connection/browser-session";
import { pickNativeCapture } from "../connection/platform";
import { invokeHost, listenHost, subscribeHost } from "../connection/tauri";
import type { ScreenInput, ScreenSettings, ScreenShareEngine, ScreenSubscription } from "./screen-types";
import type { ScreenCodec } from "./screen-codec";

export interface ScreenCapabilities {
  capture: boolean;
  systemAudio: boolean;
  excludesOwnAudio: boolean;
  encode: ScreenCodec[];
  decode: ScreenCodec[];
}

interface RoomScope { connectionId: string; channelId: string }
type FrameSource = { kind: "capture"; id: string } | { kind: "watch"; roomId: string; id: string };
type CaptureSource = { id: string; name: string; kind: "screen" | "window" | "portal" };
type SignalRequest = { id: string; room: RoomScope } & (
  | { kind: "media.capabilities"; payload: { kind: "video" } }
  | { kind: "media.transport.create"; payload: { direction: "send" | "receive"; kind: "video" } }
  | { kind: "media.transport.connect"; payload: { transportId: string; dtlsParameters: DtlsParameters } }
  | { kind: "media.transport.close"; payload: { transportId: string } }
  | { kind: "media.producer.create"; payload: { transportId: string; kind: "audio" | "video"; rtpParameters: RtpParameters } }
  | { kind: "media.consumer.create"; payload: { transportId: string; producerId: string; rtpCapabilities: RtpCapabilities } }
  | { kind: "media.consumer.resume" | "media.consumer.close"; payload: { consumerId: ConsumerOptions["id"] } }
);

type PublicationStatus = { state: "connecting" }
  | { state: "live"; producerId: string; transportId: string; codec: ScreenCodec }
  | { state: "ended"; error: string };

type ScreenEvent = { type: "captureEnded"; id: string; error: string }
  | { type: "publication"; roomId: string; revision: string; status: PublicationStatus }
  | { type: "watchStatus"; roomId: string; error: string | null; streamErrors: Record<string, string> }
  | { type: "stats"; roomId: string; revision: string; stats: ScreenStatistics };

export interface ScreenStatistics {
  bitrate: number;
  bytesSent: number;
  loss: number | null;
  rttMs: number | null;
  encoder: string;
  captureMemory: string | null;
  gpuProcessing: boolean;
}

interface WatchConfig { producerId: string; audioProducerId?: string; volume: number }

export const nativeScreenCapabilities = () => invokeHost<ScreenCapabilities>("screen_capabilities");

function frameImage(packet: ArrayBuffer) {
  if (!(packet instanceof ArrayBuffer)) throw new Error("The screen frame bridge returned a non-binary response.");
  if (packet.byteLength === 0) return;
  if (packet.byteLength < 16) throw new Error("Invalid screen frame.");
  const header = new DataView(packet, 0, 16);
  const width = header.getUint32(8, true);
  const height = header.getUint32(12, true);
  if (!width || !height || width > 2560 || height > 1440 || packet.byteLength !== 16 + width * height * 4) {
    throw new Error("Invalid screen frame dimensions.");
  }
  return new ImageData(new Uint8ClampedArray(packet, 16), width, height);
}

export class NativeScreenPlayback {
  private image?: ImageData;
  private readonly canvases = new Set<CanvasRenderingContext2D>();
  private request?: Promise<void>;
  private timer?: ReturnType<typeof setTimeout>;
  private closed = false;

  constructor(
    private readonly source: FrameSource,
    readonly setVolume?: (volume: number) => void,
    private readonly visible?: (visible: boolean) => void,
  ) {}

  private nextFrame() {
    this.request ??= invokeHost<ArrayBuffer>("screen_frame", { source: this.source }).then((packet) => {
      if (this.closed) return;
      const image = frameImage(packet);
      if (!image) return;
      this.image = image;
      for (const context of this.canvases) this.draw(context, image);
    }).finally(() => { this.request = undefined; });
    return this.request;
  }

  async firstFrame(signal: AbortSignal) {
    const deadline = performance.now() + 24_000;
    while (!this.closed && !this.image && performance.now() < deadline) {
      signal.throwIfAborted();
      await this.nextFrame();
      if (!this.image) await new Promise((resolve) => setTimeout(resolve, 40));
    }
    signal.throwIfAborted();
    if (!this.image || this.closed) throw new Error(t("errors.screenConnectionFailed"));
    return this;
  }

  private draw(context: CanvasRenderingContext2D, image: ImageData) {
    const canvas = context.canvas;
    if (canvas.width !== image.width) canvas.width = image.width;
    if (canvas.height !== image.height) canvas.height = image.height;
    context.putImageData(image, 0, 0);
  }

  private render = async () => {
    this.timer = undefined;
    if (this.closed || !this.canvases.size) return;
    const start = performance.now();
    await this.nextFrame().catch(() => {});
    if (!this.closed && this.canvases.size && this.timer === undefined) {
      this.timer = setTimeout(this.render, Math.max(0, 32 - (performance.now() - start)));
    }
  };

  attach(canvas: HTMLCanvasElement) {
    const context = canvas.getContext("2d", { alpha: false });
    if (!context || this.closed) return;
    const first = this.canvases.size === 0;
    this.canvases.add(context);
    if (this.image) this.draw(context, this.image);
    if (first) {
      this.visible?.(true);
      void this.render();
    }
    return () => {
      this.canvases.delete(context);
      if (this.canvases.size === 0) {
        clearTimeout(this.timer);
        this.timer = undefined;
        this.visible?.(false);
      }
    };
  }

  close() {
    this.closed = true;
    clearTimeout(this.timer);
    this.canvases.clear();
    this.image = undefined;
  }
}

export class NativeCapture extends EventTarget {
  readonly preview: NativeScreenPlayback;
  private stopEvents: () => void;
  private stopped = false;

  constructor(readonly id: string, readonly kind: CaptureSource["kind"], readonly hasAudio: boolean) {
    super();
    this.preview = new NativeScreenPlayback({ kind: "capture", id }, undefined, (visible) => {
      void invokeHost("screen_capture_preview", { id, visible }).catch(() => {});
    });
    this.stopEvents = subscribeHost<ScreenEvent>("korero:screen", (event) => {
      if (event.type === "captureEnded" && event.id === id) {
        this.stop();
        this.dispatchEvent(new CustomEvent("ended", { detail: event.error }));
      }
    });
  }

  stop() {
    if (this.stopped) return;
    this.stopped = true;
    this.stopEvents();
    this.preview.close();
    void invokeHost("screen_capture_close", { id: this.id }).catch(() => {});
  }
}

export async function chooseNativeScreen(scope: RoomScope, caps: ScreenCapabilities, signal: AbortSignal) {
  const sources = await invokeHost<CaptureSource[]>("screen_sources");
  signal.throwIfAborted();
  const portal = sources.find(({ kind }) => kind === "portal");
  const sourceId = portal?.id ?? await pickNativeCapture(
    sources.flatMap((source) => source.kind === "portal" ? [] : [{ ...source, kind: source.kind, thumbnail: null, icon: null }]), signal);
  const source = sources.find(({ id }) => id === sourceId);
  if (!source) throw new Error(t("errors.screenEnded"));
  const id = crypto.randomUUID();
  const capture = new NativeCapture(id, source.kind, caps.systemAudio);
  const stop = () => capture.stop();
  signal.addEventListener("abort", stop, { once: true });
  try {
    await invokeHost("screen_capture_open", { id, scope, sourceId });
    signal.throwIfAborted();
    return capture;
  } catch (error) {
    capture.stop();
    void invokeHost("screen_capture_close", { id }).catch(() => {});
    throw error;
  } finally {
    signal.removeEventListener("abort", stop);
  }
}

interface Watched {
  config: WatchConfig;
  playback: NativeScreenPlayback;
  stopped: AbortController;
}

export class NativeScreenShareEngine implements ScreenShareEngine {
  private readonly roomId = crypto.randomUUID();
  private readonly watched = new Map<string, Watched>();
  private opened?: Promise<void>;
  private unlisten?: () => void;
  private updates = Promise.resolve();
  private revision?: string;
  private producer?: (id: string) => void;
  private closed = false;
  statistics?: ScreenStatistics;

  constructor(private readonly scope: RoomScope, private readonly failed: (error: string) => void) {}

  private open() {
    if (this.closed) return Promise.reject(new Error(t("errors.screenEnded")));
    this.opened ??= (async () => {
      this.unlisten = await listenHost<ScreenEvent>("korero:screen", (event) => this.event(event));
      if (this.closed) {
        this.unlisten();
        return;
      }
      const signaling = new Channel<SignalRequest>((request) => { void this.signal(request); });
      await invokeHost("screen_open_room", { id: this.roomId, scope: this.scope, signaling });
    })();
    return this.opened;
  }

  private async signal(request: SignalRequest) {
    const { id, kind, payload, room } = request;
    let reply: { status: "ok"; value: unknown } | { status: "error"; message: string };
    try {
      if (room.connectionId !== this.scope.connectionId || room.channelId !== this.scope.channelId) {
        throw new Error(t("errors.channelChanged"));
      }
      const value = await browserSessions.screenRequest(room.connectionId, room.channelId, kind, payload);
      reply = { status: "ok", value: value ?? null };
    } catch (error) {
      reply = { status: "error", message: (error instanceof Error ? error.message : String(error)).slice(0, 1024) };
    }
    await invokeHost("screen_signal_reply", { id, roomId: this.roomId, reply }).catch(() => {});
  }

  private event(event: ScreenEvent) {
    if (this.closed || !("roomId" in event) || event.roomId !== this.roomId) return;
    if (event.type === "publication" && event.revision === this.revision) {
      if (event.status.state === "live") this.producer?.(event.status.producerId);
      if (event.status.state === "ended") this.failed(event.status.error);
    } else if (event.type === "watchStatus") {
      if (event.error) this.failed(event.error);
      for (const [id, message] of Object.entries(event.streamErrors)) {
        this.watched.get(id)?.stopped.abort(new Error(message));
      }
    } else if (event.type === "stats" && event.revision === this.revision) {
      this.statistics = event.stats;
    }
  }

  async share({ capture, volume }: ScreenInput, settings: ScreenSettings) {
    if (!(capture instanceof NativeCapture)) throw new Error(t("errors.screenEnded"));
    await this.open();
    if (this.closed) throw new Error(t("errors.screenEnded"));
    const revision = this.revision = crypto.randomUUID();
    return invokeHost<string>("screen_publish", {
      roomId: this.roomId, captureId: capture.id, revision,
      options: {
        height: settings.resolution, fps: settings.frameRate, bitrate: settings.videoBitrate,
        audio: settings.audio && capture.hasAudio ? { bitrate: settings.audioBitrate, volume } : null,
      },
    });
  }

  updateShare(input: ScreenInput, settings: ScreenSettings) { return this.share(input, settings); }

  producerChanged(handler: (id: string) => void) { this.producer = handler; }

  setVolume(volume: number) {
    void invokeHost("screen_volume", { roomId: this.roomId, volume }).catch(() => {});
  }

  private watchUpdate() {
    const next = this.updates.then(async () => {
      if (this.closed) return;
      await this.open();
      if (this.closed) return;
      const sources = [...this.watched.values()].map(({ config }) => ({ ...config }));
      await invokeHost("screen_watch", { roomId: this.roomId, sources });
    });
    this.updates = next.catch(() => {});
    return next;
  }

  watch(share: ScreenShare): ScreenSubscription {
    const id = share.producerId;
    const config: WatchConfig = { producerId: id, audioProducerId: share.audioProducerId, volume: 0 };
    const stopped = new AbortController();
    const playback = new NativeScreenPlayback({ kind: "watch", roomId: this.roomId, id }, (volume) => {
      const level = Math.max(0, Math.min(100, Math.round(volume * 100)));
      if (config.volume === level) return;
      config.volume = level;
      void this.watchUpdate().catch(() => {});
    });
    this.watched.set(id, { config, playback, stopped });
    const stream = this.watchUpdate().then(() => playback.firstFrame(stopped.signal));
    return {
      stream,
      setAudioProducer: (producerId) => {
        if (config.audioProducerId === producerId || stopped.signal.aborted) return;
        config.audioProducerId = producerId;
        void this.watchUpdate().catch(() => {});
      },
      close: async () => {
        stopped.abort();
        playback.close();
        if (this.watched.get(id)?.playback !== playback) return;
        this.watched.delete(id);
        await this.watchUpdate().catch(() => {});
      },
    };
  }

  async close() {
    if (this.closed) return;
    this.closed = true;
    this.unlisten?.();
    for (const { playback, stopped } of this.watched.values()) {
      stopped.abort();
      playback.close();
    }
    this.watched.clear();
    await this.opened?.catch(() => {});
    await invokeHost("screen_close_room", { id: this.roomId }).catch(() => {});
  }
}
