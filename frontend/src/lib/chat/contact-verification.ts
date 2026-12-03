import { createContactNonce, isContactNonce, signContactProof, verifyContactProof, type ContactProofContext,
  type DeviceIdentity, type DirectContactProof, type DirectPeer } from "korero-chat/source";
import { directRequest } from "../connection/client";
import { directConversation } from "./direct-crypto";
import { markContactKeyChanged, rememberContactProof } from "./direct-archive";
import { preferences } from "../preferences";
import { peerOnline, type ContactAddress, type ContactRoute, type ContactSession } from "./contact-routes";

const timeout = 25_000;
const concurrency = 4;

type Candidate = {
  peer?: DirectPeer;
  looking?: boolean;
  verified?: boolean;
  retryAt?: number;
};

type Connected = {
  session: ContactSession;
  candidates: Map<string, Candidate>;
  answered: Map<string, number>;
  lookups: number;
};

/** Discovers same-key candidates locally and verifies fresh proofs on each connected route. */
export class ContactVerification {
  private identity?: DeviceIdentity;
  private routes: readonly ContactRoute[] = [];
  private readonly servers = new Map<string, Connected>();
  private readonly pending = new Map<string, { address: ContactAddress; connected: Connected; candidate: Candidate;
    context: ContactProofContext; peer: DirectPeer; expiresAt: number; legacyConfirmed: boolean }>();
  private refresh?: ReturnType<typeof setInterval>;

  constructor(private readonly changed: () => void) {}

  sync(identity: DeviceIdentity | undefined, sessions: readonly ContactSession[], routes: readonly ContactRoute[]) {
    if (identity?.publicKey !== this.identity?.publicKey) this.stop();
    this.identity = identity;
    this.routes = routes;
    if (!identity) return;
    const known = new Map(sessions.map((session) => [session.origin, session]));
    for (const [origin, connected] of this.servers) {
      const next = known.get(origin);
      if (next?.snapshot.connectionId !== connected.session.snapshot.connectionId || next.serverId !== connected.session.serverId) {
        this.servers.delete(origin);
      }
    }
    for (const session of sessions) {
      if (!session.snapshot.directMessages?.contactProof) continue;
      let connected = this.servers.get(session.origin);
      if (!connected) {
        connected = { session, candidates: new Map(), answered: new Map(), lookups: 0 };
        this.servers.set(session.origin, connected);
      }
      connected.session = session;
      const present = new Set(session.snapshot.presence.map(({ accountId }) => accountId));
      for (const accountId of connected.candidates.keys()) {
        if (!present.has(accountId)) connected.candidates.delete(accountId);
      }
    }
    this.poll();
    if (this.servers.size && !this.refresh) this.refresh = setInterval(() => this.poll(), 5_000);
    if (!this.servers.size) this.stopTimer();
  }

  private stopTimer() {
    if (this.refresh) clearInterval(this.refresh);
    this.refresh = undefined;
  }

  stop() {
    this.stopTimer();
    this.servers.clear();
    this.pending.clear();
    this.identity = undefined;
    this.routes = [];
  }

  isCurrent(route: ContactRoute, session: ContactSession) {
    const connected = this.servers.get(route.origin);
    const candidate = connected?.candidates.get(route.peerId);
    return connected?.session.snapshot.connectionId === session.snapshot.connectionId && candidate?.verified === true &&
      candidate.peer?.publicKey === route.publicKey;
  }

  private active(connected: Connected, accountId: string, candidate: Candidate) {
    return this.servers.get(connected.session.origin) === connected && connected.candidates.get(accountId) === candidate;
  }

  private poll() {
    const identity = this.identity;
    if (!identity) return;
    const now = Date.now();
    for (const [nonce, proof] of this.pending) {
      if (proof.expiresAt <= now || !this.active(proof.connected, proof.peer.accountId, proof.candidate)) this.pending.delete(nonce);
    }
    const keys = new Set(this.routes.flatMap((route) => route.publicKey && !route.keyChanged && (route.proved || route.lastMessageAt !== undefined)
      ? [route.publicKey] : []));
    for (const connected of this.servers.values()) {
      const { session, candidates } = connected;
      const routes = new Map(this.routes.filter((route) => route.origin === session.origin && route.serverId === session.serverId &&
        route.ownerId === session.snapshot.account.id).map((route) => [route.peerId, route]));
      for (const { accountId } of session.snapshot.presence) {
        const route = routes.get(accountId);
        if (accountId === session.snapshot.account.id || (!keys.size && !route) || route?.keyChanged) continue;
        const candidate = candidates.get(accountId) ?? {};
        if (candidate.looking || candidate.verified || (candidate.retryAt ?? 0) > now) continue;
        if (candidate.peer && !route && !keys.has(candidate.peer.publicKey)) continue;
        if (connected.lookups >= concurrency) break;
        candidates.set(accountId, candidate);
        candidate.looking = true;
        connected.lookups++;
        void this.inspect(connected, identity, accountId, candidate, route, keys).catch(() => {
          candidate.retryAt = Date.now() + timeout;
        }).finally(() => {
          candidate.looking = false;
          connected.lookups--;
          if (this.active(connected, accountId, candidate)) this.poll();
        });
      }
    }
  }

  private async inspect(connected: Connected, identity: DeviceIdentity, accountId: string, candidate: Candidate,
    route: ContactRoute | undefined, keys: ReadonlySet<string>) {
    const { session } = connected;
    const { connectionId, account } = session.snapshot;
    const peer = candidate.peer ?? await directRequest<DirectPeer & { ownPublicKey: string }>(connectionId, "direct.peer", { accountId });
    if (!this.active(connected, accountId, candidate)) return;
    if (!peer || peer.accountId !== accountId || ("ownPublicKey" in peer && peer.ownPublicKey !== identity.publicKey)) {
      candidate.retryAt = Date.now() + timeout;
      return;
    }
    candidate.peer = peer;
    if (route?.publicKey && route.publicKey !== peer.publicKey) {
      candidate.retryAt = Infinity;
      await markContactKeyChanged(route);
      return;
    }
    if (!route && !keys.has(peer.publicKey)) return;
    const pinKey = `direct-safety-code:${JSON.stringify([session.serverId, identity.publicKey, account.id, accountId])}`;
    const pinned = await preferences.local.get(pinKey);
    if (!pinned && route && !route.publicKey) {
      candidate.retryAt = Date.now() + 10_000;
      return;
    }
    if (pinned && (await directConversation(session.serverId, account.id, identity, peer)).safetyCode !== pinned.value) {
      candidate.retryAt = Infinity;
      if (route) await markContactKeyChanged(route);
      return;
    }
    if (!this.active(connected, accountId, candidate)) return;
    const nonce = createContactNonce();
    const address = { identity: identity.publicKey, origin: session.origin, serverId: session.serverId, ownerId: account.id, peerId: accountId };
    const context = { origin: session.origin, serverId: session.serverId, requesterId: account.id, holderId: accountId, nonce };
    const expiresAt = Date.now() + timeout;
    candidate.retryAt = expiresAt;
    this.pending.set(nonce, { address, connected, candidate, context, peer, expiresAt, legacyConfirmed: Boolean(pinned) });
    await directRequest(connectionId, "direct.contactChallenge", { accountId, nonce }).catch(() => this.pending.delete(nonce));
  }

  receive(session: ContactSession, proof: DirectContactProof) {
    if (!proof || !isContactNonce(proof.nonce) || typeof proof.accountId !== "string" || proof.accountId === session.snapshot.account.id) return;
    const connected = this.servers.get(session.origin);
    const identity = this.identity;
    if (!connected || !identity || connected.session.snapshot.connectionId !== session.snapshot.connectionId ||
      connected.session.serverId !== session.serverId) return;
    const { account, connectionId } = session.snapshot;
    if (proof.signature === undefined) {
      const now = Date.now();
      for (const [nonce, expiresAt] of connected.answered) if (expiresAt <= now) connected.answered.delete(nonce);
      if (connected.answered.has(proof.nonce) || connected.answered.size >= 128 || !peerOnline(session, proof.accountId)) return;
      connected.answered.set(proof.nonce, now + timeout);
      void signContactProof({ origin: session.origin, serverId: session.serverId, requesterId: proof.accountId, holderId: account.id,
        nonce: proof.nonce }, identity).then((signature) => {
        if (this.servers.get(session.origin) === connected) return directRequest(connectionId, "direct.contactProof", { nonce: proof.nonce, signature });
      }).catch(() => {});
      return;
    }
    const pending = this.pending.get(proof.nonce);
    if (!pending || pending.connected !== connected || pending.peer.accountId !== proof.accountId || pending.expiresAt <= Date.now() ||
      !this.active(connected, proof.accountId, pending.candidate) || !peerOnline(session, proof.accountId) ||
      !verifyContactProof(pending.context, pending.peer.publicKey, proof.signature)) return;
    this.pending.delete(proof.nonce);
    pending.candidate.verified = true;
    void rememberContactProof(pending.address, pending.peer, pending.legacyConfirmed).catch(() => {});
    this.changed();
  }
}
