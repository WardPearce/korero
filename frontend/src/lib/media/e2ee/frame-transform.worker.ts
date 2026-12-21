/// <reference lib="webworker" />
import { frameGeneration, VoiceKeyring, type DeviceIdentity, type FrameKind, type IncomingVoiceKey, type Member, type OutgoingVoiceKey,
  type VoicePeer } from "korero-chat/source";

export type MediaKind = "audio" | "video";
export type TransformOptions = { role: "send" | "receive"; kind: MediaKind; senderConnectionId?: string };
export type WorkerInit = { serverId: string; channelId: string; connectionId: string; identity: DeviceIdentity };
export type ToWorker =
  | { type: "init"; init: WorkerInit }
  | { type: "members"; members: Member[] }
  | { type: "receive"; event: IncomingVoiceKey }
  | { type: "trustNewKey"; connectionId: string; accountId: string; publicKey: string }
  | { type: "streams"; options: TransformOptions; readable: ReadableStream; writable: WritableStream }
  | { type: "reply"; id: number; ok: boolean; value?: unknown }
  | { type: "close" };
export type WorkerCall =
  | { method: "send"; keys: OutgoingVoiceKey[] }
  | { method: "check"; accountId: string; publicKey: string }
  | { method: "trust"; accountId: string; publicKey: string };
export type FromWorker =
  | ({ type: "call"; id: number } & WorkerCall)
  | { type: "peers"; peers: [string, VoicePeer][] };

type EncodedFrame = { data: ArrayBuffer; type?: string };
type Transformer = { readable: ReadableStream<EncodedFrame>; writable: WritableStream<EncodedFrame>; options: TransformOptions };

const scope = self as unknown as DedicatedWorkerGlobalScope & { onrtctransform: ((event: Event & { transformer: Transformer }) => void) | null };
let keyring: VoiceKeyring | undefined;
let nextCall = 0;
const calls = new Map<number, { resolve: (value: unknown) => void; reject: (error: Error) => void }>();

function post(message: FromWorker) {
  scope.postMessage(message);
}

function call<T>(request: WorkerCall): Promise<T> {
  const id = ++nextCall;
  return new Promise<T>((resolve, reject) => {
    calls.set(id, { resolve: resolve as (value: unknown) => void, reject });
    post({ type: "call", id, ...request });
  });
}

function frameKind(kind: MediaKind, frame: EncodedFrame): FrameKind {
  if (kind === "audio") return "audio";
  return frame.type === "key" ? "videoKey" : "videoDelta";
}

/**
 * Encrypts or decrypts every frame through the session keyring. Any frame that can't be sealed or opened is dropped, so an
 * end-to-end encrypted channel never sends a clear frame and never plays one.
 */
async function transform({ role, kind, senderConnectionId }: TransformOptions, frame: EncodedFrame,
  controller: TransformStreamDefaultController<EncodedFrame>) {
  const ring = keyring;
  if (!ring) return;
  const data = new Uint8Array(frame.data);
  try {
    if (role === "send") {
      // Fetched per frame: the keyring switches keys on joins and leaves.
      const sealed = await ring.sending.encrypt(data, frameKind(kind, frame));
      frame.data = sealed.buffer as ArrayBuffer;
    } else {
      const generation = frameGeneration(data);
      if (generation === null || !senderConnectionId) return;
      const cipher = await ring.receiving(senderConnectionId, generation);
      if (!cipher) return;
      const opened = await cipher.decrypt(data, frameKind(kind, frame));
      frame.data = opened.buffer as ArrayBuffer;
    }
  } catch {
    return;
  }
  controller.enqueue(frame);
}

function pipe(readable: ReadableStream<EncodedFrame>, writable: WritableStream<EncodedFrame>, options: TransformOptions) {
  void readable.pipeThrough(new TransformStream<EncodedFrame, EncodedFrame>({
    transform: (frame, controller) => transform(options, frame, controller),
  })).pipeTo(writable).catch(() => {});
}

scope.onrtctransform = ({ transformer }) => pipe(transformer.readable, transformer.writable, transformer.options);

scope.onmessage = ({ data }: MessageEvent<ToWorker>) => {
  switch (data.type) {
    case "init": {
      if (keyring) return;
      const ring = new VoiceKeyring({
        ...data.init,
        send: (keys) => call<void>({ method: "send", keys }),
        pins: {
          check: (accountId, publicKey) => call({ method: "check", accountId, publicKey }),
          trust: (accountId, publicKey) => call({ method: "trust", accountId, publicKey }),
        },
      });
      ring.onChange(() => post({ type: "peers", peers: [...ring.peers].map(([id, peer]) => [id, { ...peer }]) }));
      keyring = ring;
      return;
    }
    case "members":
      void keyring?.members(data.members).catch(() => {});
      return;
    case "receive":
      void keyring?.receive(data.event);
      return;
    case "trustNewKey":
      void keyring?.trustNewKey(data.connectionId, data.accountId, data.publicKey).catch(() => {});
      return;
    case "streams":
      pipe(data.readable, data.writable, data.options);
      return;
    case "reply": {
      const pending = calls.get(data.id);
      calls.delete(data.id);
      if (data.ok) pending?.resolve(data.value);
      else pending?.reject(new Error("The request failed."));
      return;
    }
    case "close":
      keyring?.close();
      keyring = undefined;
      for (const pending of calls.values()) pending.reject(new Error("The voice keyring closed."));
      calls.clear();
      scope.close();
  }
};
