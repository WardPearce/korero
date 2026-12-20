import type { DeviceIdentity } from "./identity.js";
import type { Member } from "./types.js";
import { frameCipher, generateSenderKey, ratchetSenderKey, unwrapSenderKey, wrapSenderKey } from "./voice-e2ee.js";
import type { FrameCipher, SenderKey, VoiceKeyContext } from "./voice-e2ee.js";

/** One wrapped key for the `media.key` request. */
export type OutgoingVoiceKey = { connectionId: string; generation: number; ciphertext: string; signature: string };
/** The `media.key` event the server relays from another member. */
export type IncomingVoiceKey = { connectionId: string; accountId: string; generation: number; ciphertext: string; signature: string };

export type KeyringOptions = {
  serverId: string;
  channelId: string;
  connectionId: string;
  identity: DeviceIdentity;
  send(keys: OutgoingVoiceKey[]): Promise<void>;
  /** Stored identity keys per account for this server and signed-in identity. */
  pins: KeyPins;
  now?: () => number;
  setTimer?: (fn: () => void, ms: number) => unknown;
};

/** Trust store. `check` stores the key on first sight and returns "new". The frontend version also checks DM safety-code pins (spec decision 9). */
export interface KeyPins {
  check(accountId: string, publicKey: string): Promise<"new" | "known" | "changed">;
  trust(accountId: string, publicKey: string): Promise<void>;
}

export type KeyTrust = "new" | "known" | "changed" | "conflict";
export type VoicePeer = { accountId: string; publicKey: string; hasKey: boolean; since: number; trust: KeyTrust };

/** How far ahead of its newest known key a receiver derives a sender's ratchet. */
const lookahead = 8;
/** How long a sender waits after sending a rotated key before encrypting with it. */
const switchDelay = 1000;
/** How long a receiver keeps a sender's older generations once a newer one is in use. */
const retention = 10_000;
/** Key messages from unknown or untrusted connections are held briefly, in case the member list or trust catches up. */
const holdTime = 10_000;
const holdPerConnection = 4;
const holdConnections = 64;

type Own = { key: SenderKey; cipher: FrameCipher };
type Receiver = {
  /** Keys the sender delivered, or derived keys that have opened a frame. Only these anchor the lookahead. */
  keys: Map<number, SenderKey>;
  /** Derived keys that haven't opened a frame yet. */
  candidates: Map<number, SenderKey>;
  ciphers: Map<number, Promise<FrameCipher | undefined>>;
  /** The newest generation a frame has been opened with. */
  current: number;
  /** When each superseded generation is dropped. */
  retire: Map<number, number>;
};

const exchanges = (trust: KeyTrust | undefined) => trust === "new" || trust === "known";

/**
 * Manages this connection's sender key in an end-to-end encrypted voice channel and the keys other members send it.
 *
 * Lifecycle:
 * - The first `members()` call creates generation 0 and sends it to every trusted member.
 * - A join ratchets the key once per `members()` call, switches straight away and sends the new key to the joiners only.
 * - A leave (or a member losing trust) creates a fresh random key at the next generation, sends it to the remaining trusted
 *   members and switches 1000 ms later. A join in that window ratchets the pending key and switches at once; a leave in that
 *   window replaces the pending key with a new fresh one and restarts the wait.
 * - A trusted member that hasn't received any key yet (it became trusted, or an earlier send failed) gets the current key,
 *   plus the pending one during a rotation.
 */
export class VoiceKeyring {
  readonly #options: KeyringOptions;
  readonly #now: () => number;
  readonly #setTimer: (fn: () => void, ms: number) => unknown;
  #chain: Promise<void> = Promise.resolve();
  #closed = false;
  #own: Own | undefined;
  #pending: Own | undefined;
  #timerToken = 0;
  /** Connections that hold at least one of this connection's keys. */
  #sentTo = new Set<string>();
  #previous: Set<string> | undefined;
  #peers = new Map<string, VoicePeer>();
  #receivers = new Map<string, Receiver>();
  #trustCache = new Map<string, "new" | "known" | "changed">();
  #held = new Map<string, { at: number; event: IncomingVoiceKey }[]>();
  #listeners = new Set<() => void>();

  constructor(options: KeyringOptions) {
    this.#options = options;
    this.#now = options.now ?? Date.now;
    this.#setTimer = options.setTimer ?? ((fn, ms) => setTimeout(fn, ms));
  }

  /** The cipher this connection encrypts with now. Throws before the first `members()` call finishes, and after `close()`. */
  get sending(): FrameCipher {
    if (this.#closed) throw new Error("The voice keyring is closed.");
    if (!this.#own) throw new Error("The voice key isn't ready yet.");
    return this.#own.cipher;
  }

  /** Senders and whether each has delivered a key; the UI reads this. */
  get peers(): ReadonlyMap<string, Readonly<VoicePeer>> {
    return this.#peers;
  }

  onChange(listener: () => void): () => void {
    this.#listeners.add(listener);
    return () => { this.#listeners.delete(listener); };
  }

  /** Call with the channel's current members on every snapshot. Ratchets on joins, rotates on leaves. */
  members(members: readonly Member[]): Promise<void> {
    return this.#serialize(() => this.#members(members));
  }

  /** Handles a `media.key` event payload. Ignores keys from non-members and keys that don't verify. Never throws. */
  receive(event: IncomingVoiceKey): Promise<void> {
    return this.#serialize(() => this.#receive(event, true)).catch(() => {});
  }

  /** Replaces the stored key for a "changed" account with its current key and starts exchanging keys with it. No-op for "conflict". */
  trustNewKey(accountId: string): Promise<void> {
    return this.#serialize(() => this.#trustNewKey(accountId));
  }

  /** A cipher for a sender's frame generation, deriving ratchet steps (≤ 8). Undefined if the key isn't known yet. */
  async receiving(senderConnectionId: string, generation: number): Promise<FrameCipher | undefined> {
    if (this.#closed || !Number.isInteger(generation) || generation < 0) return undefined;
    const receiver = this.#receivers.get(senderConnectionId);
    if (!receiver) return undefined;
    this.#prune(receiver);
    let cached = receiver.ciphers.get(generation);
    if (!cached) {
      cached = this.#derive(senderConnectionId, receiver, generation).catch(() => undefined);
      receiver.ciphers.set(generation, cached);
    }
    const cipher = await cached;
    if (this.#receivers.get(senderConnectionId) !== receiver) return undefined;
    if (!cipher) {
      if (receiver.ciphers.get(generation) === cached) receiver.ciphers.delete(generation);
      return undefined;
    }
    if (receiver.retire.has(generation) && receiver.retire.get(generation)! <= this.#now()) return undefined;
    return cipher;
  }

  close() {
    if (this.#closed) return;
    this.#closed = true;
    this.#timerToken++;
    this.#own?.key.key.fill(0);
    this.#pending?.key.key.fill(0);
    this.#own = this.#pending = undefined;
    for (const receiver of this.#receivers.values()) this.#dropReceiver(receiver);
    this.#receivers.clear();
    this.#peers.clear();
    this.#held.clear();
    this.#sentTo.clear();
    this.#listeners.clear();
  }

  #serialize(task: () => Promise<void>): Promise<void> {
    const run = this.#chain.then(() => (this.#closed ? undefined : task()));
    this.#chain = run.catch(() => {});
    return run;
  }

  #notify() {
    for (const listener of [...this.#listeners]) {
      try { listener(); } catch { /* A listener's failure must not stop key handling. */ }
    }
  }

  #context(sender: string, recipient: string): VoiceKeyContext {
    return { serverId: this.#options.serverId, channelId: this.#options.channelId, senderConnectionId: sender, recipientConnectionId: recipient };
  }

  async #cipherFor(key: SenderKey): Promise<Own> {
    return { key, cipher: await frameCipher(this.#options.channelId, this.#options.connectionId, key) };
  }

  async #trustOf(members: Member[]) {
    const byAccount = new Map<string, Set<string>>();
    for (const member of members) {
      const keys = byAccount.get(member.accountId) ?? new Set();
      keys.add(member.publicKey!);
      byAccount.set(member.accountId, keys);
    }
    const trust = new Map<string, KeyTrust>();
    for (const [accountId, keys] of byAccount) {
      if (keys.size > 1) {
        trust.set(accountId, "conflict");
        continue;
      }
      const publicKey = [...keys][0]!;
      const cacheKey = `${accountId}\n${publicKey}`;
      let result = this.#trustCache.get(cacheKey);
      if (!result) {
        result = await this.#options.pins.check(accountId, publicKey);
        this.#trustCache.set(cacheKey, result);
      }
      trust.set(accountId, result);
    }
    return trust;
  }

  async #members(list: readonly Member[]) {
    const self = this.#options.connectionId;
    const members = list.filter((member) => member.connectionId !== self && typeof member.publicKey === "string" && member.publicKey);
    const trust = await this.#trustOf(members);
    if (this.#closed) return;

    const now = this.#now();
    const current = new Map(members.map((member) => [member.connectionId, member]));
    const before = this.#snapshot();
    for (const [connectionId, peer] of this.#peers) {
      const member = current.get(connectionId);
      if (!member || member.accountId !== peer.accountId || member.publicKey !== peer.publicKey) this.#forget(connectionId);
    }
    for (const member of current.values()) {
      const memberTrust = trust.get(member.accountId)!;
      const peer = this.#peers.get(member.connectionId);
      if (peer) peer.trust = memberTrust;
      else this.#peers.set(member.connectionId, { accountId: member.accountId, publicKey: member.publicKey!, hasKey: false, since: now,
        trust: memberTrust });
      if (!exchanges(memberTrust)) this.#dropKeys(member.connectionId);
    }
    const trusted = [...current.keys()].filter((id) => exchanges(this.#peers.get(id)!.trust));
    const trustedSet = new Set(trusted);
    const previous = this.#previous;
    this.#previous = new Set(current.keys());

    if (!this.#own) {
      this.#own = await this.#cipherFor(generateSenderKey(0));
      if (this.#closed) return;
    } else if (previous) {
      const revoked = [...this.#sentTo].filter((id) => !trustedSet.has(id));
      const joiners = trusted.filter((id) => !previous.has(id));
      if (revoked.length) {
        for (const id of revoked) this.#sentTo.delete(id);
        const base = this.#pending ?? this.#own;
        const fresh = await this.#cipherFor(generateSenderKey(base.key.generation + 1));
        if (this.#closed) return;
        this.#pending = fresh;
        const token = ++this.#timerToken;
        this.#setTimer(() => {
          if (this.#closed || token !== this.#timerToken || this.#pending !== fresh) return;
          this.#own = fresh;
          this.#pending = undefined;
        }, switchDelay);
        await this.#sendKey(fresh.key, trusted);
      } else if (joiners.length) {
        const base = this.#pending ?? this.#own;
        const next = await this.#cipherFor(await ratchetSenderKey(base.key));
        if (this.#closed) return;
        this.#timerToken++;
        this.#pending = undefined;
        this.#own = next;
        // Members who held the old key derive this one, so only the joiners need it.
        await this.#sendKey(next.key, joiners);
      }
    }
    await this.#catchUp(trusted);
    for (const id of trusted) await this.#replay(id);
    this.#expireHeld();
    if (before !== this.#snapshot()) this.#notify();
  }

  /** Sends the current key (and any pending one) to trusted members that hold none of this connection's keys. */
  async #catchUp(trusted: string[]) {
    const missing = trusted.filter((id) => !this.#sentTo.has(id));
    if (!missing.length || !this.#own) return;
    const pending = this.#pending;
    await this.#sendKey(this.#own.key, missing, pending ? [pending.key] : []);
  }

  /** Sends each key in its own `media.key` request, so no request has more entries than the channel has members. */
  async #sendKey(key: SenderKey, recipients: string[], extra: SenderKey[] = []) {
    let delivered = recipients;
    for (const each of [key, ...extra]) delivered = await this.#sendOne(each, delivered);
    for (const recipient of delivered) this.#sentTo.add(recipient);
  }

  /** Returns the recipients the key was sent to. */
  async #sendOne(key: SenderKey, recipients: string[]): Promise<string[]> {
    const keys: OutgoingVoiceKey[] = [];
    for (const recipient of recipients) {
      const peer = this.#peers.get(recipient);
      if (!peer) continue;
      try {
        const wrapped = await wrapSenderKey(this.#context(this.#options.connectionId, recipient), this.#options.identity, peer.publicKey, key);
        keys.push({ connectionId: recipient, ...wrapped });
      } catch {
        // A key that can't be wrapped for this peer is retried on the next snapshot.
      }
    }
    if (!keys.length || this.#closed) return [];
    try {
      await this.#options.send(keys);
    } catch {
      return [];
    }
    return keys.map((entry) => entry.connectionId);
  }

  async #receive(event: IncomingVoiceKey, hold: boolean) {
    const peer = this.#peers.get(event.connectionId);
    if (!peer || peer.accountId !== event.accountId || !exchanges(peer.trust)) {
      if (hold) this.#hold(event);
      return;
    }
    let key: SenderKey;
    try {
      key = await unwrapSenderKey(this.#context(event.connectionId, this.#options.connectionId), this.#options.identity, peer.publicKey,
        { generation: event.generation, ciphertext: event.ciphertext, signature: event.signature });
    } catch {
      return;
    }
    if (this.#closed || this.#peers.get(event.connectionId) !== peer || !exchanges(peer.trust)) {
      key.key.fill(0);
      return;
    }
    let receiver = this.#receivers.get(event.connectionId);
    if (!receiver) {
      receiver = { keys: new Map(), candidates: new Map(), ciphers: new Map(), current: -1, retire: new Map() };
      this.#receivers.set(event.connectionId, receiver);
    }
    const known = receiver.keys.get(key.generation);
    if (known) known.key.fill(0);
    receiver.keys.set(key.generation, key);
    // Unconfirmed ciphers at or above this generation may have been derived from an older key across a rotation, so they
    // are rebuilt from the delivered key on next use.
    for (const generation of [...receiver.ciphers.keys()]) {
      if (generation === key.generation || (generation > key.generation && !receiver.keys.has(generation))) receiver.ciphers.delete(generation);
    }
    for (const [generation, candidate] of receiver.candidates) {
      if (generation < key.generation) continue;
      candidate.key.fill(0);
      receiver.candidates.delete(generation);
    }
    if (key.generation < receiver.current && !receiver.retire.has(key.generation)) receiver.retire.set(key.generation, this.#now() + retention);
    if (!peer.hasKey) {
      peer.hasKey = true;
      this.#notify();
    }
  }

  async #trustNewKey(accountId: string) {
    const accountPeers = [...this.#peers.entries()].filter(([, peer]) => peer.accountId === accountId);
    if (!accountPeers.length || accountPeers.some(([, peer]) => peer.trust !== "changed")) return;
    const publicKey = accountPeers[0]![1].publicKey;
    await this.#options.pins.trust(accountId, publicKey);
    if (this.#closed) return;
    this.#trustCache.set(`${accountId}\n${publicKey}`, "known");
    const ids: string[] = [];
    for (const [connectionId, peer] of accountPeers) {
      if (this.#peers.get(connectionId) !== peer) continue;
      peer.trust = "known";
      ids.push(connectionId);
    }
    this.#notify();
    await this.#catchUp(ids);
    for (const id of ids) await this.#replay(id);
  }

  #hold(event: IncomingVoiceKey) {
    let list = this.#held.get(event.connectionId);
    if (!list) {
      if (this.#held.size >= holdConnections) this.#held.delete(this.#held.keys().next().value!);
      list = [];
      this.#held.set(event.connectionId, list);
    }
    list.push({ at: this.#now(), event });
    if (list.length > holdPerConnection) list.shift();
  }

  async #replay(connectionId: string) {
    const list = this.#held.get(connectionId);
    if (!list) return;
    this.#held.delete(connectionId);
    const cutoff = this.#now() - holdTime;
    for (const { at, event } of list) if (at > cutoff) await this.#receive(event, false);
  }

  #expireHeld() {
    const cutoff = this.#now() - holdTime;
    for (const [connectionId, list] of this.#held) {
      const fresh = list.filter((entry) => entry.at > cutoff);
      if (fresh.length) this.#held.set(connectionId, fresh);
      else this.#held.delete(connectionId);
    }
  }

  async #derive(sender: string, receiver: Receiver, generation: number): Promise<FrameCipher | undefined> {
    let key = receiver.keys.get(generation);
    if (!key) {
      let base: SenderKey | undefined;
      for (const known of receiver.keys.values()) {
        if (known.generation < generation && generation - known.generation <= lookahead && (!base || known.generation > base.generation)) {
          base = known;
        }
      }
      if (!base) return undefined;
      let step = base;
      while (step.generation < generation) {
        const next = await ratchetSenderKey(step);
        if (step !== base) step.key.fill(0);
        step = next;
      }
      if (this.#receivers.get(sender) !== receiver) {
        step.key.fill(0);
        return undefined;
      }
      receiver.candidates.get(generation)?.key.fill(0);
      receiver.candidates.set(generation, step);
      key = step;
    }
    const inner = await frameCipher(this.#options.channelId, sender, key);
    return {
      generation,
      encrypt: inner.encrypt,
      decrypt: async (frame, kind) => {
        const opened = await inner.decrypt(frame, kind);
        this.#confirm(sender, receiver, generation);
        return opened;
      },
    };
  }

  /** A frame opened under `generation`, so its key is genuine: keep it as an anchor and retire older generations. */
  #confirm(sender: string, receiver: Receiver, generation: number) {
    if (this.#closed || this.#receivers.get(sender) !== receiver) return;
    const candidate = receiver.candidates.get(generation);
    if (candidate) {
      receiver.candidates.delete(generation);
      if (receiver.keys.has(generation)) candidate.key.fill(0);
      else receiver.keys.set(generation, candidate);
    }
    if (generation > receiver.current) this.#advance(receiver, generation);
  }

  #advance(receiver: Receiver, generation: number) {
    receiver.current = generation;
    const deadline = this.#now() + retention;
    for (const older of new Set([...receiver.keys.keys(), ...receiver.candidates.keys(), ...receiver.ciphers.keys()])) {
      if (older < generation && !receiver.retire.has(older)) receiver.retire.set(older, deadline);
    }
  }

  #prune(receiver: Receiver) {
    const now = this.#now();
    for (const [generation, deadline] of receiver.retire) {
      if (deadline > now) continue;
      receiver.keys.get(generation)?.key.fill(0);
      receiver.keys.delete(generation);
      receiver.candidates.get(generation)?.key.fill(0);
      receiver.candidates.delete(generation);
      receiver.ciphers.delete(generation);
      receiver.retire.delete(generation);
    }
  }

  #dropReceiver(receiver: Receiver) {
    for (const key of [...receiver.keys.values(), ...receiver.candidates.values()]) key.key.fill(0);
    receiver.keys.clear();
    receiver.candidates.clear();
    receiver.ciphers.clear();
  }

  #dropKeys(connectionId: string) {
    const receiver = this.#receivers.get(connectionId);
    if (receiver) this.#dropReceiver(receiver);
    this.#receivers.delete(connectionId);
    const peer = this.#peers.get(connectionId);
    if (peer) peer.hasKey = false;
  }

  #forget(connectionId: string) {
    this.#dropKeys(connectionId);
    // `#sentTo` keeps the connection so the next snapshot rotates the key away from it.
    this.#peers.delete(connectionId);
  }

  #snapshot() {
    return JSON.stringify([...this.#peers].map(([id, peer]) => [id, peer.accountId, peer.publicKey, peer.trust, peer.hasKey]));
  }
}
