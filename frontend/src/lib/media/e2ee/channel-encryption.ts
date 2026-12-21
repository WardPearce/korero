import Dexie, { liveQuery } from "dexie";
import { safetyCodeFor, safetyPinKey } from "#lib/chat/safety-pins";
import { preferences } from "#lib/preferences";
import type { DeviceIdentity, IncomingVoiceKey, KeyPins, Member, OutgoingVoiceKey, VoicePeer } from "korero-chat/source";
import type { FromWorker, MediaKind, ToWorker, TransformOptions, WorkerCall, WorkerInit } from "./frame-transform.worker";
import { voiceE2eeSupport, type VoiceE2eeSupport } from "./support";

/** The subset of a Dexie key-value table the pins use, so they can be tested without IndexedDB. */
export interface PinStore {
  get(key: string): Promise<{ key: string; value: unknown } | undefined>;
  put(entry: { key: string; value: unknown }): Promise<unknown>;
  delete(key: string): Promise<void>;
  transaction?<T>(run: () => Promise<T>): Promise<T>;
}

/**
 * Voice identity pins for one server and signed-in identity: the first key seen for an account is stored, and later keys
 * are compared with it. `ownerId`, the signed-in account, is for the DM safety-code pins, which are keyed by it.
 */
export function createVoiceKeyPins(store: PinStore, serverId: string, ownerId: string, identity: DeviceIdentity): KeyPins {
  const firstUseKey = (accountId: string) => `voice-identity-pin:${JSON.stringify([serverId, identity.publicKey, accountId])}`;
  const verifiedKey = (accountId: string) => safetyPinKey(serverId, identity.publicKey, ownerId, accountId);
  const atomic = <T>(run: () => Promise<T>) => store.transaction ? store.transaction(run) : run();
  const codeFor = (accountId: string, publicKey: string) =>
    Dexie.waitFor(safetyCodeFor(serverId, ownerId, identity, { accountId, publicKey }).catch(() => undefined));
  return {
    async check(accountId, publicKey) {
      if (accountId === ownerId) return publicKey === identity.publicKey ? "known" : "changed";
      return atomic(async () => {
        const verified = await store.get(verifiedKey(accountId));
        if (verified) {
          const code = await codeFor(accountId, publicKey);
          if (!code || verified.value !== code) return "changed";
        }
        const key = firstUseKey(accountId);
        const pinned = await store.get(key);
        if (!pinned) await store.put({ key, value: publicKey });
        if (verified) return "known";
        return !pinned ? "new" : pinned.value === publicKey ? "known" : "changed";
      });
    },
    async trust(accountId, publicKey) {
      if (accountId === ownerId) return;
      await atomic(async () => {
        const key = verifiedKey(accountId);
        const verified = await store.get(key);
        if (verified) {
          const code = await codeFor(accountId, publicKey);
          if (!code) throw new Error("Invalid member identity.");
          if (verified.value !== code) await store.delete(key);
        }
        await store.put({ key: firstUseKey(accountId), value: publicKey });
      });
    },
  };
}

type EncodedStreams = { createEncodedStreams(): { readable: ReadableStream; writable: WritableStream } };

export type ChannelEncryptionOptions = WorkerInit & {
  /** Sends a request on the voice session; `media.key` goes through it. */
  request: <T>(type: string, payload: Record<string, unknown>) => Promise<T>;
  ownerId: string;
  pins: KeyPins;
  onFailure: () => void;
};

/** The keyring surface the UI reads. The keyring itself runs in the frame worker. */
export interface KeyringView {
  readonly peers: ReadonlyMap<string, Readonly<VoicePeer>>;
  onChange(listener: () => void): () => void;
  trustNewKey(connectionId: string, accountId: string, publicKey: string): void;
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
  private roster: Member[] = [];
  private observedPinKeys = "";
  private pinSubscription: { unsubscribe(): void } | undefined;

  constructor(private readonly options: ChannelEncryptionOptions) {
    const mode = voiceE2eeSupport();
    if (!mode) throw new Error("This browser can't encrypt voice frames.");
    this.mode = mode;
    this.worker = new Worker(new URL("./frame-transform.worker.ts", import.meta.url), { type: "module" });
    this.worker.onmessage = ({ data }: MessageEvent<FromWorker>) => this.handle(data);
    this.worker.onerror = () => this.fail();
    this.worker.onmessageerror = () => this.fail();
    const { serverId, channelId, connectionId, identity } = options;
    try {
      this.post({ type: "init", init: { serverId, channelId, connectionId, identity: { publicKey: identity.publicKey, privateKey: identity.privateKey } } });
    } catch (error) {
      this.worker.terminate();
      throw error;
    }
    const encryption = this;
    this.keyring = {
      get peers() { return encryption.peers; },
      onChange(listener) {
        encryption.listeners.add(listener);
        return () => { encryption.listeners.delete(listener); };
      },
      trustNewKey(connectionId, accountId, publicKey) { encryption.post({ type: "trustNewKey", connectionId, accountId, publicKey }); },
    };
    registry.get(connectionId)?.close();
    registry.set(connectionId, this);
  }

  get safetyScope() {
    const { serverId, ownerId, identity } = this.options;
    return { serverId, ownId: ownerId, identity };
  }

  /** Call with the channel's members on every snapshot. */
  members(members: readonly Member[]) {
    if (this.closed) return;
    this.roster = members.map((member) => ({ ...member }));
    this.post({ type: "members", members: this.roster });
    const { serverId, ownId, identity } = this.safetyScope;
    const keys = [...new Set(members
      .filter((member) => member.accountId !== ownId && member.publicKey)
      .map((member) => safetyPinKey(serverId, identity.publicKey, ownId, member.accountId)))].sort();
    const observed = JSON.stringify(keys);
    if (observed === this.observedPinKeys) return;
    this.observedPinKeys = observed;
    this.pinSubscription?.unsubscribe();
    this.pinSubscription = keys.length ? liveQuery(() => preferences.local.bulkGet(keys)).subscribe({
      // A direct message can pin a key even when the call's roster hasn't changed.
      next: () => this.post({ type: "members", members: this.roster }),
      error: () => this.fail(),
    }) : undefined;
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
    if (this.detach()) this.worker.postMessage({ type: "close" } satisfies ToWorker);
  }

  private fail() {
    if (!this.detach()) return;
    this.worker.terminate();
    this.options.onFailure();
  }

  private detach() {
    if (this.closed) return false;
    this.closed = true;
    if (registry.get(this.options.connectionId) === this) registry.delete(this.options.connectionId);
    this.pinSubscription?.unsubscribe();
    this.pinSubscription = undefined;
    this.worker.onmessage = null;
    this.worker.onerror = null;
    this.worker.onmessageerror = null;
    this.peers = new Map();
    this.notify();
    this.listeners.clear();
    return true;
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
      this.notify();
      return;
    }
    const { id } = message;
    void this.serve(message).then((value) => this.post({ type: "reply", id, ok: true, value }),
      () => this.post({ type: "reply", id, ok: false }));
  }

  private notify() {
    for (const listener of [...this.listeners]) {
      try { listener(); } catch { /* One listener's failure must not stop the others. */ }
    }
  }

  private serve(call: WorkerCall): Promise<unknown> {
    switch (call.method) {
      case "send": return this.options.request<void>("media.key", { keys: call.keys satisfies OutgoingVoiceKey[] }).then(() => undefined);
      case "check": return this.options.pins.check(call.accountId, call.publicKey);
      case "trust": return this.options.pins.trust(call.accountId, call.publicKey);
    }
  }
}
