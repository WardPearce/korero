import type { Config } from "../config";
import { fail } from "../security/errors";
import type { Peer } from "./types";

/**
 * Every open connection, indexed the ways the server looks them up, and the helpers that send to them.
 */
export class Connections {
  /** Every open socket, by Bun's socket ID, authenticated or not. */
  readonly sockets = new Map<string, Peer>();
  /** Authenticated connections by connection ID. */
  readonly connected = new Map<string, Peer>();
  /** Authenticated connections grouped by account ID. */
  readonly online = new Map<string, Set<Peer>>();
  /** Voice channel members by channel ID. */
  readonly memberships = new Map<string, Set<Peer>>();
  /** Connections reading a channel's chat without joining it, by channel ID. */
  readonly viewers = new Map<string, Set<Peer>>();

  /** Sockets that have not authenticated yet, in total and by client address. */
  private pending = 0;
  private readonly pendingBySource = new Map<string, number>();
  private readonly pendingLimitPerSource: number;

  /** `dropped` runs when a socket stops accepting data. */
  constructor(private readonly limits: Config["limits"], private readonly dropped: (peer: Peer) => void) {
    this.pendingLimitPerSource = Math.min(limits.pending_connections_per_ip, Math.max(1, Math.floor(limits.pending_connections / 2)));
  }

  /** Counts a new unauthenticated socket, or returns false when too many are already waiting. */
  admit(source: string) {
    const fromSource = this.pendingBySource.get(source) ?? 0;
    if (this.pending >= this.limits.pending_connections || fromSource >= this.pendingLimitPerSource) return false;
    this.pending++;
    this.pendingBySource.set(source, fromSource + 1);
    return true;
  }

  /** Stops counting a socket as pending, once it authenticates or closes. */
  release(source: string) {
    this.pending--;
    const remaining = this.pendingBySource.get(source)! - 1;
    if (remaining) this.pendingBySource.set(source, remaining);
    else this.pendingBySource.delete(source);
  }

  /** The authenticated connection with this ID, or a `NOT_FOUND` error. */
  find(connectionId: string) {
    return this.connected.get(connectionId) ?? fail("NOT_FOUND");
  }

  /** Every authenticated connection. */
  everyone() {
    return [...this.online.values()].flatMap((group) => [...group]);
  }

  /** An account's connections. */
  ofAccount(accountId: string) {
    return [...this.online.get(accountId) ?? []];
  }

  send(peer: Peer, text: string) {
    if (!peer.closed && peer.socket.sendText(text) === 0) this.dropped(peer);
  }

  event(peer: Peer, type: string, payload: unknown) {
    this.send(peer, JSON.stringify({ version: 1, type, payload }));
  }

  broadcast(peers: Iterable<Peer> | undefined, type: string, payload: unknown, except?: Peer) {
    if (!peers) return;
    const text = JSON.stringify({ version: 1, type, payload });
    for (const peer of [...peers]) if (peer !== except) this.send(peer, text);
  }

  broadcastAll(type: string, payload: unknown, except?: Peer) {
    this.broadcast(this.everyone(), type, payload, except);
  }

  /** Tells every client to fetch a fresh snapshot. */
  invalidateAll() {
    this.broadcastAll("state.invalidated", {});
  }
}
