import type { IncomingVoiceKey, KeyPins, Member, OutgoingVoiceKey, VoicePeer } from "korero-chat/source";
import type { FromWorker, MediaKind, ToWorker, TransformOptions, WorkerCall, WorkerInit } from "./frame-transform.worker";
import { voiceE2eeSupport, type VoiceE2eeSupport } from "./support";

/** The subset of a Dexie key-value table the pins use, so they can be tested without IndexedDB. */
export interface PinStore {
  get(key: string): Promise<{ key: string; value: unknown } | undefined>;
  put(entry: { key: string; value: unknown }): Promise<unknown>;
}

/**
 * Voice identity pins for one server and signed-in identity: the first key seen for an account is stored, and later keys
 * are compared with it. `ownerId`, the signed-in account, is for the DM safety-code pins, which are keyed by it.
 */
export function createVoiceKeyPins(store: PinStore, serverId: string, ownerId: string, identity: { publicKey: string }): KeyPins {
  void ownerId;
  const key = (accountId: string) => `voice-identity-pin:${JSON.stringify([serverId, identity.publicKey, accountId])}`;
  return {
    async check(accountId, publicKey) {
      const pinned = await store.get(key(accountId));
      if (!pinned) {
        await store.put({ key: key(accountId), value: publicKey });
        return "new";
      }
      return pinned.value === publicKey ? "known" : "changed";
    },
    async trust(accountId, publicKey) {
      await store.put({ key: key(accountId), value: publicKey });
    },
  };
}

type EncodedStreams = { createEncodedStreams(): { readable: ReadableStream; writable: WritableStream } };

export type ChannelEncryptionOptions = WorkerInit & {
  /** Sends a request on the voice session; `media.key` goes through it. */
  request: <T>(type: string, payload: Record<string, unknown>) => Promise<T>;
  pins: KeyPins;
};

/** The keyring surface the UI reads. The keyring itself runs in the frame worker. */
export interface KeyringView {
  readonly peers: ReadonlyMap<string, Readonly<VoicePeer>>;
  onChange(listener: () => void): () => void;
  trustNewKey(accountId: string): void;
}

const registry = new Map<string, ChannelEncryption>();

/** The end-to-end encryption running for a voice connection, if its channel is end-to-end encrypted. */
export function channelEncryption(connectionId: string) {
  return registry.get(connectionId);
}

/**
 * End-to-end encryption for one voice session: one frame worker, which holds the session's `VoiceKeyring`, encrypts and
 * decrypts every voice, screen and camera frame. This side relays key messages and pin lookups for the worker.
 */
export class ChannelEncryption {
  readonly mode: VoiceE2eeSupport;
  readonly keyring: KeyringView;
  private readonly worker: Worker;
  private peers: ReadonlyMap<string, Readonly<VoicePeer>> = new Map();
  private readonly listeners = new Set<() => void>();
  private closed = false;

  constructor(private readonly options: ChannelEncryptionOptions) {
    const mode = voiceE2eeSupport();
    if (!mode) throw new Error("This browser can't encrypt voice frames.");
    this.mode = mode;
    this.worker = new Worker(new URL("./frame-transform.worker.ts", import.meta.url), { type: "module" });
    this.worker.onmessage = ({ data }: MessageEvent<FromWorker>) => this.handle(data);
    const { serverId, channelId, connectionId, identity } = options;
    this.post({ type: "init", init: { serverId, channelId, connectionId, identity: { publicKey: identity.publicKey, privateKey: identity.privateKey } } });
    const encryption = this;
    this.keyring = {
      get peers() { return encryption.peers; },
      onChange(listener) {
        encryption.listeners.add(listener);
        return () => { encryption.listeners.delete(listener); };
      },
      trustNewKey(accountId) { encryption.post({ type: "trustNewKey", accountId }); },
    };
    registry.get(connectionId)?.close();
    registry.set(connectionId, this);
  }

  /** Call with the channel's members on every snapshot. */
  members(members: readonly Member[]) {
    this.post({ type: "members", members: members.map((member) => ({ ...member })) });
  }

  /** Handles a `media.key` event. */
  receive(event: IncomingVoiceKey) {
    this.post({ type: "receive", event });
  }

  /** Extra `RTCPeerConnection` settings every transport in this session needs. */
  transportSettings(): Partial<RTCConfiguration> {
    return this.mode === "streams" ? ({ encodedInsertableStreams: true } as Partial<RTCConfiguration>) : {};
  }

  /** Encrypts everything the sender sends. Call it before the sender is negotiated, from mediasoup's `onRtpSender`. */
  attachSender(sender: RTCRtpSender, kind: MediaKind) {
    this.attach(sender, { role: "send", kind });
  }

  /** Decrypts what the receiver gets from `senderConnectionId`, dropping frames that don't open. */
  attachReceiver(receiver: RTCRtpReceiver, kind: MediaKind, senderConnectionId: string) {
    this.attach(receiver, { role: "receive", kind, senderConnectionId });
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    if (registry.get(this.options.connectionId) === this) registry.delete(this.options.connectionId);
    this.worker.postMessage({ type: "close" } satisfies ToWorker);
    this.listeners.clear();
    this.peers = new Map();
  }

  private attach(target: RTCRtpSender | RTCRtpReceiver, options: TransformOptions) {
    if (this.closed) throw new Error("The voice encryption closed.");
    if (this.mode === "script") {
      target.transform = new RTCRtpScriptTransform(this.worker, options);
      return;
    }
    const { readable, writable } = (target as unknown as EncodedStreams).createEncodedStreams();
    this.worker.postMessage({ type: "streams", options, readable, writable } satisfies ToWorker, [readable, writable]);
  }

  private post(message: ToWorker) {
    if (!this.closed) this.worker.postMessage(message);
  }

  private handle(message: FromWorker) {
    if (this.closed) return;
    if (message.type === "peers") {
      this.peers = new Map(message.peers);
      for (const listener of [...this.listeners]) {
        try { listener(); } catch { /* One listener's failure must not stop the others. */ }
      }
      return;
    }
    const { id } = message;
    void this.serve(message).then((value) => this.post({ type: "reply", id, ok: true, value }),
      () => this.post({ type: "reply", id, ok: false }));
  }

  private serve(call: WorkerCall): Promise<unknown> {
    switch (call.method) {
      case "send": return this.options.request<void>("media.key", { keys: call.keys satisfies OutgoingVoiceKey[] }).then(() => undefined);
      case "check": return this.options.pins.check(call.accountId, call.publicKey);
      case "trust": return this.options.pins.trust(call.accountId, call.publicKey);
    }
  }
}
