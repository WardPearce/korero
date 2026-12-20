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

type Recipient = {
  connectionId: string;
  publicKey: string;
  /** The newest of this connection's generations the recipient holds or can derive; -1 for none. */
  holds: number;
  /** The oldest generation the recipient may be given: the first key made once it became trusted. */
  entitled: number;
  /**
   * Set once any key is handed to `send()` for this recipient, whether or not `send()` succeeds: the server may have relayed
   * it anyway, so the recipient leaving forces a rotation. `holds` only drives retries.
   */
  attempted: boolean;
};
/** A connection under one identity; a new identity under the same connection ID is a different slot. */
const slot = (member: { connectionId: string; accountId: string; publicKey?: string }) =>
  JSON.stringify([member.connectionId, member.accountId, member.publicKey]);
/** Received keys kept per sender beyond the generation in use. */
const futureKeys = 8;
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
 * - A connection becomes a joiner whenever it becomes trusted: listed for the first time, a conflict resolving, "Trust new
 *   key", or a new identity under the same connection ID. It never gets a key older than the first one made after that.
 * - A connection that had keys and stops being a trusted member under the same identity (left, lost trust, or its identity
 *   changed) forces a rotation.
 * - Each snapshot resends the current and pending keys to trusted members that are behind (an earlier send failed), but
 *   only keys they are entitled to.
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
  /** Trusted member identities this connection exchanges keys with, by `slot()`. */
  #recipients = new Map<string, Recipient>();
  /** Slots that were trusted in the previous snapshot; undefined before the first one. */
  #previousTrusted: Set<string> | undefined;
  #lastMembers: readonly Member[] = [];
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

  /**
   * A cipher for a sender's frame generation, deriving ratchet steps (≤ 8). Undefined if the key isn't known yet.
   * Call it for every frame rather than keeping the cipher: a cipher already handed out keeps working after its generation
   * is retired.
   */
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
    this.#recipients.clear();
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
    this.#lastMembers = list;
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
    const trusted = [...current.values()].filter((member) => exchanges(this.#peers.get(member.connectionId)!.trust));
    const slots = new Map(trusted.map((member) => [slot(member), member]));
    const previousTrusted = this.#previousTrusted;
    this.#previousTrusted = new Set(slots.keys());
    const joiners = [...slots.keys()].filter((key) => !previousTrusted?.has(key));
    const enter = (key: string, entitled: number) => {
      const member = slots.get(key)!;
      this.#recipients.set(key, { connectionId: member.connectionId, publicKey: member.publicKey!, holds: -1, entitled,
        attempted: false });
    };

    if (!this.#own) {
      this.#own = await this.#cipherFor(generateSenderKey(0));
      if (this.#closed) return;
      for (const key of joiners) enter(key, 0);
    } else {
      let rotate = false;
      for (const [key, recipient] of this.#recipients) {
        if (slots.has(key)) continue;
        if (recipient.attempted || recipient.holds >= 0) rotate = true;
        this.#recipients.delete(key);
      }
      if (rotate) {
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
        for (const key of joiners) enter(key, fresh.key.generation);
      } else if (joiners.length) {
        const base = this.#pending ?? this.#own;
        const next = await this.#cipherFor(await ratchetSenderKey(base.key));
        if (this.#closed) return;
        this.#timerToken++;
        this.#pending = undefined;
        this.#own = next;
        // Members who hold the old key derive this one, so only the joiners (and anyone behind) are sent it.
        for (const recipient of this.#recipients.values()) {
          if (recipient.holds === base.key.generation) recipient.holds = next.key.generation;
        }
        for (const key of joiners) enter(key, next.key.generation);
      }
    }
    await this.#deliver();
    for (const member of trusted) await this.#replay(member.connectionId);
    this.#expireHeld();
    if (before !== this.#snapshot()) this.#notify();
  }

  /**
   * Sends the current key, then any pending one, to each recipient entitled to it that doesn't hold it yet. Each key goes in
   * its own `media.key` request, so no request has more entries than the channel has members.
   */
  async #deliver() {
    for (const own of [this.#own, this.#pending]) {
      if (!own || this.#closed) continue;
      const generation = own.key.generation;
      const behind = [...this.#recipients.values()].filter((recipient) => recipient.entitled <= generation && recipient.holds < generation);
      for (const recipient of await this.#sendOne(own.key, behind)) recipient.holds = Math.max(recipient.holds, generation);
    }
  }

  /** Returns the recipients the key was sent to. */
  async #sendOne(key: SenderKey, recipients: Recipient[]): Promise<Recipient[]> {
    const keys: OutgoingVoiceKey[] = [];
    const sent: Recipient[] = [];
    for (const recipient of recipients) {
      try {
        const wrapped = await wrapSenderKey(this.#context(this.#options.connectionId, recipient.connectionId), this.#options.identity,
          recipient.publicKey, key);
        keys.push({ connectionId: recipient.connectionId, ...wrapped });
        sent.push(recipient);
      } catch {
        // A key that can't be wrapped for this peer is retried on the next snapshot.
      }
    }
    if (!keys.length || this.#closed) return [];
    for (const recipient of sent) recipient.attempted = true;
    try {
      await this.#options.send(keys);
    } catch {
      return [];
    }
    return sent;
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
    const future = [...receiver.keys.keys()].filter((generation) => generation > receiver!.current).sort((a, b) => a - b);
    // Keep the newest: keys are signed by the sender, and a muted sender may rotate many times before its next frame.
    for (const generation of future.slice(0, Math.max(0, future.length - futureKeys))) {
      receiver.keys.get(generation)!.key.fill(0);
      receiver.keys.delete(generation);
      receiver.ciphers.delete(generation);
    }
    if (!peer.hasKey) {
      peer.hasKey = true;
      this.#notify();
    }
  }

  async #trustNewKey(accountId: string) {
    const accountPeers = [...this.#peers.values()].filter((peer) => peer.accountId === accountId);
    if (!accountPeers.length || accountPeers.some((peer) => peer.trust !== "changed")) return;
    const publicKey = accountPeers[0]!.publicKey;
    await this.#options.pins.trust(accountId, publicKey);
    if (this.#closed) return;
    const prefix = `${accountId}\n`;
    for (const key of [...this.#trustCache.keys()]) if (key.startsWith(prefix)) this.#trustCache.delete(key);
    this.#trustCache.set(`${accountId}\n${publicKey}`, "known");
    // Re-running the last snapshot treats the newly trusted connections as joiners.
    await this.#members(this.#lastMembers);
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
      encrypt: async () => { throw new Error("A receiving cipher can't encrypt."); },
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
    // `#recipients` keeps the slot so the next reconcile rotates the key away from it.
    this.#peers.delete(connectionId);
  }

  #snapshot() {
    return JSON.stringify([...this.#peers].map(([id, peer]) => [id, peer.accountId, peer.publicKey, peer.trust, peer.hasKey]));
  }
}
