import { expect, test } from "bun:test";
import { frameCipher, generateIdentity, VoiceKeyring, wrapSenderKey, generateSenderKey } from "../src";
import type { DeviceIdentity, KeyPins, Member, SenderKey } from "../src";

type Sent = { from: string; to: string; generation: number };
type Event = { connectionId: string; accountId: string; generation: number; ciphertext: string; signature: string };

class Clock {
  time = 1_000_000;
  private timers: { at: number; fn: () => void }[] = [];
  now = () => this.time;
  setTimer = (fn: () => void, ms: number) => { this.timers.push({ at: this.time + ms, fn }); return fn; };
  advance(ms: number) {
    const end = this.time + ms;
    for (;;) {
      const due = this.timers.filter((timer) => timer.at <= end).sort((a, b) => a.at - b.at)[0];
      if (!due) break;
      this.timers.splice(this.timers.indexOf(due), 1);
      this.time = due.at;
      due.fn();
    }
    this.time = end;
  }
}

class FakePins implements KeyPins {
  stored = new Map<string, string>();
  trusted: [string, string][] = [];
  async check(accountId: string, publicKey: string) {
    const known = this.stored.get(accountId);
    if (known === undefined) {
      this.stored.set(accountId, publicKey);
      return "new" as const;
    }
    return known === publicKey ? "known" as const : "changed" as const;
  }
  async trust(accountId: string, publicKey: string) {
    this.trusted.push([accountId, publicKey]);
    this.stored.set(accountId, publicKey);
  }
}

type Party = { connectionId: string; accountId: string; identity: DeviceIdentity; ring: VoiceKeyring; pins: FakePins };

class Net {
  clock = new Clock();
  parties = new Map<string, Party>();
  log: Sent[] = [];
  events: (Event & { to: string })[] = [];
  /** Connections whose `send()` delivers the keys and then rejects anyway. */
  failAfterDelivery = new Set<string>();
  /** How many upcoming `send()` calls from each connection throw. */
  failFrom = new Map<string, number>();
  /** When set, deliveries are held until `flush()`. */
  hold = false;
  private held: (() => Promise<void>)[] = [];
  private inflight: Promise<void>[] = [];

  async add(connectionId: string, accountId: string, identity?: DeviceIdentity, pins = new FakePins()) {
    const id = identity ?? await generateIdentity();
    const party: Party = { connectionId, accountId, identity: id, pins, ring: undefined as unknown as VoiceKeyring };
    party.ring = new VoiceKeyring({
      serverId: "server", channelId: "channel", connectionId, identity: id, pins,
      now: this.clock.now, setTimer: this.clock.setTimer,
      send: async (keys) => {
        const failures = this.failFrom.get(connectionId) ?? 0;
        if (failures > 0) {
          this.failFrom.set(connectionId, failures - 1);
          throw new Error("send failed");
        }
        for (const key of keys) {
          this.log.push({ from: connectionId, to: key.connectionId, generation: key.generation });
          const event: Event = { connectionId, accountId, generation: key.generation, ciphertext: key.ciphertext, signature: key.signature };
          this.events.push({ ...event, to: key.connectionId });
          const deliver = async () => { await this.parties.get(key.connectionId)?.ring.receive(event); };
          if (this.hold) this.held.push(deliver);
          else this.inflight.push(deliver());
        }
        if (this.failAfterDelivery.has(connectionId)) throw new Error("send reported failure");
      },
    });
    this.parties.set(connectionId, party);
    return party;
  }

  member(connectionId: string, publicKey?: string): Member {
    const party = this.parties.get(connectionId)!;
    return { connectionId, accountId: party.accountId, publicKey: publicKey ?? party.identity.publicKey, displayName: connectionId,
      muted: false, deafened: false, adminMuted: false };
  }

  /** Gives every listed party the same member list, then lets all key messages arrive. */
  async snapshot(ids: string[], to: string[] = ids) {
    const members = ids.map((id) => this.member(id));
    await Promise.all(to.map((id) => this.parties.get(id)!.ring.members(members)));
    await this.settle();
  }

  async settle() {
    while (this.inflight.length) {
      const batch = this.inflight.splice(0);
      await Promise.all(batch);
    }
  }

  async flush() {
    for (const deliver of this.held.splice(0)) this.inflight.push(deliver());
    await this.settle();
  }

  ring(id: string) { return this.parties.get(id)!.ring; }
}

const frame = Uint8Array.of(0xfc, 1, 2, 3, 4, 5, 6, 7);

async function canRead(net: Net, reader: string, sender: string) {
  const sealed = await net.ring(sender).sending.encrypt(frame, "audio");
  const cipher = await net.ring(reader).receiving(sender, net.ring(sender).sending.generation);
  if (!cipher) return false;
  expect(await cipher.decrypt(sealed, "audio")).toEqual(frame);
  return true;
}

test("members exchange keys and decrypt each other", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.snapshot(["a", "b"]);
  expect(net.ring("a").sending.generation).toBe(0);
  expect(await canRead(net, "b", "a")).toBe(true);
  expect(await canRead(net, "a", "b")).toBe(true);
  expect(net.ring("a").peers.get("b")).toMatchObject({ accountId: "bob", hasKey: true, trust: "new" });
  expect(net.ring("a").peers.has("a")).toBe(false);
});

test("a join ratchets: the joiner gets generation + 1 and cannot read generation 0", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.snapshot(["a", "b"]);
  const before = await net.ring("a").sending.encrypt(frame, "audio");
  await net.add("c", "carol");
  await net.snapshot(["a", "b", "c"]);
  expect(net.ring("a").sending.generation).toBe(1);
  expect(net.log.filter((entry) => entry.from === "a" && entry.to === "c").map((entry) => entry.generation)).toEqual([1]);
  expect(await net.ring("c").receiving("a", 0)).toBeUndefined();
  expect(await canRead(net, "c", "a")).toBe(true);
  // Bob derives generation 1 himself and still reads generation 0.
  expect(await canRead(net, "b", "a")).toBe(true);
  expect(await (await net.ring("b").receiving("a", 0))!.decrypt(before, "audio")).toEqual(frame);
});

test("receiver derives two ratchet steps", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.snapshot(["a", "b"]);
  await net.add("c", "carol");
  await net.add("d", "dave");
  await net.snapshot(["a", "b", "c"], ["a", "c"]);
  await net.snapshot(["a", "b", "c", "d"], ["a", "c", "d"]);
  expect(net.ring("a").sending.generation).toBe(2);
  expect(net.log.filter((entry) => entry.from === "a" && entry.to === "b").map((entry) => entry.generation)).toEqual([0]);
  expect(await canRead(net, "b", "a")).toBe(true);
});

test("several joins in one snapshot ratchet once", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.snapshot(["a", "b"]);
  await net.add("c", "carol");
  await net.add("d", "dave");
  await net.snapshot(["a", "b", "c", "d"]);
  expect(net.ring("a").sending.generation).toBe(1);
  expect(await canRead(net, "c", "a")).toBe(true);
  expect(await canRead(net, "d", "a")).toBe(true);
});

test("receivers don't derive beyond eight ratchet steps", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.snapshot(["a", "b"]);
  expect(await net.ring("b").receiving("a", 8)).toBeDefined();
  expect(await net.ring("b").receiving("a", 9)).toBeUndefined();
});

test("a leave rotates to a fresh key after 1000 ms, and the leaver never receives it", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.add("c", "carol");
  await net.snapshot(["a", "b", "c"]);
  const generation = net.ring("a").sending.generation;
  const logged = net.log.length;
  await net.snapshot(["a", "b"]);
  net.clock.advance(999);
  expect(net.ring("a").sending.generation).toBe(generation);
  net.clock.advance(1);
  expect(net.ring("a").sending.generation).toBe(generation + 1);
  const after = net.log.slice(logged);
  expect(after.some((entry) => entry.to === "c")).toBe(false);
  expect(after.some((entry) => entry.from === "a" && entry.to === "b" && entry.generation === generation + 1)).toBe(true);
  // The rotated key is random, not a ratchet carol could derive.
  expect(await net.ring("c").receiving("a", generation + 1)).toBeDefined();
  const sealed = await net.ring("a").sending.encrypt(frame, "audio");
  const derived = await net.ring("c").receiving("a", generation + 1);
  await expect(derived!.decrypt(sealed, "audio")).rejects.toThrow();
  expect(await canRead(net, "b", "a")).toBe(true);
});

test("rejoin under a new connection gets only the rotated key", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  const carol = await net.add("c", "carol");
  await net.snapshot(["a", "b", "c"]);
  const generation = net.ring("a").sending.generation;
  await net.snapshot(["a", "b"]);
  await net.add("c2", "carol", carol.identity);
  await net.snapshot(["a", "b", "c2"]);
  const keys = net.log.filter((entry) => entry.to === "c2" && entry.from === "a");
  expect(keys.length).toBeGreaterThan(0);
  expect(keys.every((entry) => entry.generation > generation)).toBe(true);
  net.clock.advance(1000);
  expect(await canRead(net, "c2", "a")).toBe(true);
  expect(await canRead(net, "b", "a")).toBe(true);
});

test("a join while a rotation is pending ratchets the pending key and switches at once", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.add("c", "carol");
  await net.snapshot(["a", "b", "c"]);
  await net.snapshot(["a", "b"]);
  expect(net.ring("a").sending.generation).toBe(0);
  await net.add("d", "dave");
  await net.snapshot(["a", "b", "d"]);
  // Fresh key at 1 went to bob; the ratchet of it at 2 went to dave, and alice uses it now.
  expect(net.ring("a").sending.generation).toBe(2);
  expect(net.log.filter((entry) => entry.from === "a" && entry.to === "d").map((entry) => entry.generation)).toEqual([2]);
  expect(net.log.some((entry) => entry.to === "c" && entry.generation > 0)).toBe(false);
  expect(await canRead(net, "b", "a")).toBe(true);
  expect(await canRead(net, "d", "a")).toBe(true);
  // The stale switch timer doesn't move alice back.
  net.clock.advance(1000);
  expect(net.ring("a").sending.generation).toBe(2);
});

test("decrypts once the late key arrives", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.add("c", "carol");
  await net.snapshot(["a", "b", "c"]);
  net.hold = true;
  await net.snapshot(["a", "b"]);
  net.clock.advance(1000);
  const sealed = await net.ring("a").sending.encrypt(frame, "audio");
  // Bob can only guess a ratchet of generation 0, which doesn't open a rotated key's frames.
  const guess = await net.ring("b").receiving("a", 1);
  if (guess) await expect(guess.decrypt(sealed, "audio")).rejects.toThrow();
  net.hold = false;
  await net.flush();
  expect(await (await net.ring("b").receiving("a", 1))!.decrypt(sealed, "audio")).toEqual(frame);
});

test("a ratchet guessed across a rotation is rebuilt when the rotated key arrives", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.add("c", "carol");
  await net.add("d", "dave");
  await net.snapshot(["a", "b", "c"]);
  net.hold = true;
  await net.snapshot(["a", "b"], ["a"]);
  await net.snapshot(["a", "b", "d"], ["a"]);
  expect(net.ring("a").sending.generation).toBe(2);
  const sealed = await net.ring("a").sending.encrypt(frame, "audio");
  const guess = await net.ring("b").receiving("a", 2);
  await expect(guess!.decrypt(sealed, "audio")).rejects.toThrow();
  net.hold = false;
  await net.flush();
  expect(await (await net.ring("b").receiving("a", 2))!.decrypt(sealed, "audio")).toEqual(frame);
});

test("previous generation is kept for 10 s after rotation, then dropped", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.add("c", "carol");
  await net.snapshot(["a", "b", "c"]);
  const old = await net.ring("a").sending.encrypt(frame, "audio");
  await net.snapshot(["a", "b"]);
  net.clock.advance(1000);
  expect(await canRead(net, "b", "a")).toBe(true);
  net.clock.advance(9_999);
  expect(await (await net.ring("b").receiving("a", 0))!.decrypt(old, "audio")).toEqual(frame);
  net.clock.advance(1);
  expect(await net.ring("b").receiving("a", 0)).toBeUndefined();
  expect(await canRead(net, "b", "a")).toBe(true);
});

test("a frame with a forged generation doesn't retire the real key", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.snapshot(["a", "b"]);
  const forged = await net.ring("b").receiving("a", 5);
  const sealed = await net.ring("a").sending.encrypt(frame, "audio");
  await expect(forged!.decrypt(sealed, "audio")).rejects.toThrow();
  net.clock.advance(60_000);
  expect(await canRead(net, "b", "a")).toBe(true);
  // An unconfirmed derived generation doesn't extend the lookahead.
  expect(await net.ring("b").receiving("a", 13)).toBeUndefined();
});

test("keys from a connection not in the member list are ignored", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.add("x", "mallory");
  await net.snapshot(["a", "b"]);
  await net.snapshot(["a", "x"], ["x"]);
  expect(net.log.some((entry) => entry.from === "x" && entry.to === "a")).toBe(true);
  expect([...net.ring("a").peers.keys()]).toEqual(["b"]);
  expect(await net.ring("a").receiving("x", 0)).toBeUndefined();
});

test("a member that disappears is forgotten", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.snapshot(["a", "b"]);
  expect(await net.ring("a").receiving("b", 0)).toBeDefined();
  await net.snapshot(["a"], ["a"]);
  expect(net.ring("a").peers.has("b")).toBe(false);
  expect(await net.ring("a").receiving("b", 0)).toBeUndefined();
});

test("a key signed by the wrong identity is ignored", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  const other = await generateIdentity();
  await net.ring("b").members([net.member("a"), net.member("b")]);
  // Alice is told bob's key is `other`, so bob's real signature doesn't verify.
  await net.ring("a").members([net.member("a"), net.member("b", other.publicKey)]);
  await net.settle();
  for (const event of net.events.filter((entry) => entry.connectionId === "b" && entry.to === "a")) {
    await net.ring("a").receive(event);
  }
  expect(net.ring("a").peers.get("b")).toMatchObject({ hasKey: false, publicKey: other.publicKey });
  expect(await net.ring("a").receiving("b", 0)).toBeUndefined();
});

test("receive never throws on malformed input", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.snapshot(["a", "b"]);
  await net.ring("a").receive({ connectionId: "b", accountId: "bob", generation: -1, ciphertext: "x", signature: "y" });
  await net.ring("a").receive({ connectionId: "b", accountId: "eve", generation: 0, ciphertext: "x", signature: "y" });
  expect(await canRead(net, "a", "b")).toBe(true);
});

test("first sight pins the key and marks it new; later sight is known", async () => {
  const net = new Net();
  const pins = new FakePins();
  await net.add("a", "alice", undefined, pins);
  await net.add("b", "bob");
  await net.snapshot(["a", "b"]);
  expect(net.ring("a").peers.get("b")!.trust).toBe("new");
  expect(pins.stored.get("bob")).toBe(net.parties.get("b")!.identity.publicKey);
  // The same keyring keeps showing "new" on later snapshots.
  await net.snapshot(["a", "b"], ["a"]);
  expect(net.ring("a").peers.get("b")!.trust).toBe("new");
  const second = await net.add("a2", "alice", net.parties.get("a")!.identity, pins);
  await second.ring.members([net.member("a2"), net.member("b")]);
  expect(second.ring.peers.get("b")!.trust).toBe("known");
});

test("a changed key blocks both directions until trusted", async () => {
  const net = new Net();
  const pins = new FakePins();
  const oldKey = (await generateIdentity()).publicKey;
  pins.stored.set("bob", oldKey);
  await net.add("a", "alice", undefined, pins);
  await net.add("b", "bob");
  const changes: number[] = [];
  net.ring("a").onChange(() => changes.push(1));
  await net.snapshot(["a", "b"]);
  const newKey = net.parties.get("b")!.identity.publicKey;
  expect(net.ring("a").peers.get("b")).toMatchObject({ trust: "changed", hasKey: false });
  expect(net.log.some((entry) => entry.from === "a" && entry.to === "b")).toBe(false);
  expect(await net.ring("a").receiving("b", 0)).toBeUndefined();
  expect(changes.length).toBeGreaterThan(0);

  const generation = net.ring("a").sending.generation;
  await net.ring("a").trustNewKey("b", "bob", newKey);
  await net.settle();
  expect(pins.trusted).toEqual([["bob", newKey]]);
  // Bob is treated as a joiner: alice ratchets and bob never gets an earlier key.
  expect(net.ring("a").sending.generation).toBe(generation + 1);
  expect(net.log.filter((entry) => entry.from === "a" && entry.to === "b").map((entry) => entry.generation)).toEqual([generation + 1]);
  expect(net.ring("a").peers.get("b")).toMatchObject({ trust: "known", hasKey: true });
  expect(net.log.some((entry) => entry.from === "a" && entry.to === "b")).toBe(true);
  expect(await canRead(net, "b", "a")).toBe(true);
  expect(await canRead(net, "a", "b")).toBe(true);
});

test("one account with two keys is a conflict and cannot be trusted", async () => {
  const net = new Net();
  const pins = new FakePins();
  await net.add("a", "alice", undefined, pins);
  await net.add("b1", "bob");
  await net.add("b2", "bob");
  await net.snapshot(["a", "b1", "b2"]);
  expect(net.ring("a").peers.get("b1")!.trust).toBe("conflict");
  expect(net.ring("a").peers.get("b2")!.trust).toBe("conflict");
  expect(net.log.some((entry) => entry.from === "a")).toBe(false);
  expect(net.ring("a").peers.get("b1")!.hasKey).toBe(false);
  await net.ring("a").trustNewKey("b1", "bob", net.member("b1").publicKey!);
  expect(net.ring("a").peers.get("b1")!.trust).toBe("conflict");
  expect(net.ring("a").peers.get("b2")!.trust).toBe("conflict");
  expect(pins.trusted).toEqual([]);
  expect(pins.stored.has("bob")).toBe(false);
});

test("peers record when they first appeared", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.snapshot(["a", "b"]);
  const since = net.ring("a").peers.get("b")!.since;
  expect(since).toBe(net.clock.time);
  net.clock.advance(5000);
  await net.snapshot(["a", "b"], ["a"]);
  expect(net.ring("a").peers.get("b")!.since).toBe(since);
});

test("members without a public key are left out", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  const bare = { ...net.member("b") };
  delete bare.publicKey;
  await net.ring("a").members([net.member("a"), bare]);
  expect(net.ring("a").peers.size).toBe(0);
  expect(net.log.length).toBe(0);
});

test("close stops timers and makes later calls no-ops", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.add("c", "carol");
  await net.snapshot(["a", "b", "c"]);
  await net.snapshot(["a", "b"]);
  net.ring("b").close();
  const logged = net.log.length;
  net.clock.advance(1000);
  await net.ring("b").members([net.member("a"), net.member("b"), net.member("c")]);
  await net.settle();
  expect(net.log.length).toBe(logged);
  expect(net.ring("b").peers.size).toBe(0);
  expect(await net.ring("b").receiving("a", 0)).toBeUndefined();
  expect(() => net.ring("b").sending).toThrow();
});

const sentTo = (net: Net, from: string, to: string) => net.log.filter((entry) => entry.from === from && entry.to === to).map((entry) => entry.generation);

test("a conflict that resolves treats the connection as a joiner", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.add("e1", "eve");
  await net.add("e2", "eve");
  await net.snapshot(["a", "b", "e1", "e2"], ["a"]);
  expect(net.ring("a").sending.generation).toBe(0);
  expect(sentTo(net, "a", "e1")).toEqual([]);
  await net.snapshot(["a", "b", "e1"], ["a"]);
  expect(net.ring("a").sending.generation).toBe(1);
  expect(sentTo(net, "a", "e1")).toEqual([1]);
  expect(sentTo(net, "a", "b")).toEqual([0]);
});

test("a joiner whose rotation-time send fails gets the rotated key later, never the pre-join key", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.add("c", "carol");
  await net.add("d", "dave");
  await net.snapshot(["a", "b", "c"]);
  net.failFrom.set("a", 1);
  await net.snapshot(["a", "b", "d"], ["a"]);
  expect(sentTo(net, "a", "d")).toEqual([]);
  await net.snapshot(["a", "b", "d"], ["a", "d"]);
  expect(sentTo(net, "a", "d")).toEqual([1]);
  expect(sentTo(net, "a", "b")).toEqual([0, 1]);
  net.clock.advance(1000);
  expect(await canRead(net, "d", "a")).toBe(true);
  expect(await canRead(net, "b", "a")).toBe(true);
});

test("a failed rotation send is retried for existing members", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.add("c", "carol");
  await net.snapshot(["a", "b", "c"]);
  net.failFrom.set("a", 1);
  await net.snapshot(["a", "b"], ["a"]);
  net.clock.advance(1000);
  expect(net.ring("a").sending.generation).toBe(1);
  expect(sentTo(net, "a", "b")).toEqual([0]);
  await net.snapshot(["a", "b"], ["a"]);
  expect(sentTo(net, "a", "b")).toEqual([0, 1]);
  expect(await canRead(net, "b", "a")).toBe(true);
});

test("a new identity under the same connection forces a rotation and is treated as a joiner", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.add("c", "carol");
  await net.snapshot(["a", "b", "c"]);
  const other = await generateIdentity();
  const relisted: Member = { ...net.member("c"), accountId: "mallory", publicKey: other.publicKey };
  await net.ring("a").members([net.member("a"), net.member("b"), relisted]);
  await net.settle();
  expect(sentTo(net, "a", "c")).toEqual([0, 1]);
  expect(sentTo(net, "a", "b")).toEqual([0, 1]);
  net.clock.advance(1000);
  expect(net.ring("a").sending.generation).toBe(1);
  expect(net.ring("a").peers.get("c")).toMatchObject({ accountId: "mallory", hasKey: false });
});

test("a receiving cipher can't encrypt", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.snapshot(["a", "b"]);
  const cipher = await net.ring("a").receiving("b", 0);
  await expect(cipher!.encrypt(frame, "audio")).rejects.toThrow();
});

test("trusting a new key forgets the old key's trust", async () => {
  const net = new Net();
  const pins = new FakePins();
  const bob = await net.add("b", "bob");
  pins.stored.set("bob", bob.identity.publicKey);
  await net.add("a", "alice", undefined, pins);
  await net.snapshot(["a", "b"], ["a"]);
  expect(net.ring("a").peers.get("b")!.trust).toBe("known");
  const newer = await generateIdentity();
  await net.ring("a").members([net.member("a"), net.member("b", newer.publicKey)]);
  expect(net.ring("a").peers.get("b")!.trust).toBe("changed");
  await net.ring("a").trustNewKey("b", "bob", bob.identity.publicKey);
  expect(pins.trusted).toEqual([]);
  expect(net.ring("a").peers.get("b")!.trust).toBe("changed");
  await net.ring("a").trustNewKey("b", "bob", newer.publicKey);
  expect(net.ring("a").peers.get("b")!.trust).toBe("known");
  await net.ring("a").members([net.member("a"), net.member("b")]);
  expect(net.ring("a").peers.get("b")!.trust).toBe("changed");
});

test("a sender can't make a receiver store keys for many future generations", async () => {
  const net = new Net();
  const alice = await net.add("a", "alice");
  const bob = await net.add("b", "bob");
  await net.snapshot(["a", "b"]);
  const context = { serverId: "server", channelId: "channel", senderConnectionId: "b", recipientConnectionId: "a" };
  let latest: SenderKey | undefined;
  for (let generation = 1; generation <= 20; generation++) {
    const key = generateSenderKey(generation);
    latest = key;
    const wrapped = await wrapSenderKey(context, bob.identity, alice.identity.publicKey, key);
    await net.ring("a").receive({ connectionId: "b", accountId: "bob", ...wrapped });
  }
  const sealed = await (await frameCipher("channel", "b", latest!)).encrypt(frame, "audio");
  expect(await (await net.ring("a").receiving("b", 20))!.decrypt(sealed, "audio")).toEqual(frame);
  // The oldest are dropped: generations 0..12 can neither be found nor derived from a kept key.
  expect(await net.ring("a").receiving("b", 0)).toBeUndefined();
  expect(await net.ring("a").receiving("b", 12)).toBeUndefined();
  expect(await net.ring("a").receiving("b", 13)).toBeDefined();
});

test("a leaver whose key send was reported as failed still forces a rotation", async () => {
  const net = new Net();
  await net.add("a", "alice");
  await net.add("b", "bob");
  await net.add("c", "carol");
  net.failAfterDelivery.add("a");
  await net.snapshot(["a", "b", "c"]);
  net.failAfterDelivery.delete("a");
  // The server relayed it anyway: carol holds alice's key though alice's send() rejected.
  expect(net.ring("c").peers.get("a")!.hasKey).toBe(true);
  const logged = net.log.length;
  await net.snapshot(["a", "b"]);
  net.clock.advance(1000);
  expect(net.ring("a").sending.generation).toBe(1);
  expect(net.log.slice(logged).some((entry) => entry.to === "c")).toBe(false);
  expect(await canRead(net, "b", "a")).toBe(true);
});
