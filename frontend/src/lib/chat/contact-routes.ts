import type { Snapshot, TypingEntry } from "../connection/client";

export interface ContactAddress {
  identity: string;
  origin: string;
  serverId: string;
  ownerId: string;
  peerId: string;
}

export interface ContactRoute extends ContactAddress {
  key: string;
  peerName: string;
  publicKey?: string;
  proved?: true;
  legacyConfirmed?: true;
  lastMessageAt?: number;
  keyChanged?: true;
  closed?: true;
  /** False is a pending request to remove a server-side block. */
  blocked?: boolean;
  /** The server has reported this block in an authenticated snapshot. */
  blockConfirmed?: true;
}

export interface ContactSession {
  origin: string;
  serverId: string;
  snapshot: Snapshot;
  unread: ReadonlyMap<string, number>;
  typing?: readonly TypingEntry[];
}

export interface DirectContact {
  key: string;
  name: string;
  routes: ContactRoute[];
  online: boolean;
  unread: number;
  closed: boolean;
  blocked: boolean;
}

export function contactRouteKey({ identity, origin, serverId, ownerId, peerId }: ContactAddress) {
  return JSON.stringify([identity, origin, serverId, ownerId, peerId]);
}

export function contactSession(route: ContactRoute, sessions: readonly ContactSession[]) {
  return sessions.find(({ origin, serverId, snapshot }) => origin === route.origin && serverId === route.serverId && snapshot.account.id === route.ownerId);
}

export function routeBlocked(route: ContactRoute, sessions: readonly ContactSession[]) {
  return route.blocked === true || contactSession(route, sessions)?.snapshot.directMessages?.blockedAccounts?.includes(route.peerId) === true;
}

export function peerOnline(session: ContactSession, peerId: string) {
  return session.snapshot.presence.some(({ accountId }) => accountId === peerId);
}

export function directContacts(routes: readonly ContactRoute[], sessions: readonly ContactSession[], isCurrent: (route: ContactRoute, session: ContactSession) => boolean) {
  const groups = new Map<string, ContactRoute[]>();
  for (const route of routes) {
    const key = route.proved && route.publicKey && !route.keyChanged ? `key:${route.publicKey}` : route.key;
    const group = groups.get(key) ?? [];
    group.push(route);
    groups.set(key, group);
  }
  return [...groups].flatMap(([key, routes]): DirectContact[] => {
    const conversations = routes.filter(({ lastMessageAt }) => lastMessageAt !== undefined).sort((a, b) => b.lastMessageAt! - a.lastMessageAt!);
    if (!conversations.length) return [];
    let online = false;
    let unread = 0;
    for (const route of routes) {
      const session = contactSession(route, sessions);
      if (!session || route.keyChanged) continue;
      if (peerOnline(session, route.peerId) && (!route.proved || isCurrent(route, session))) online = true;
      if (!routeBlocked(route, sessions)) unread += session.unread.get(route.peerId) ?? 0;
    }
    return [{ key, name: conversations[0]!.peerName, routes, online, unread,
      closed: conversations.every((route) => route.closed), blocked: routes.some((route) => routeBlocked(route, sessions)) }];
  }).sort((a, b) => a.name.localeCompare(b.name) || a.key.localeCompare(b.key));
}

/** A contact linked across servers by a proved identity key, rather than one server-local route. */
export function linkedContact(contact: Pick<DirectContact, "key">) {
  return contact.key.startsWith("key:");
}

export function canSendDirect(session: ContactSession) {
  return session.snapshot.directMessages?.canSend ?? session.snapshot.serverPermissions.includes("text");
}

export function retainsOffline(session: ContactSession) {
  const policy = session.snapshot.directMessages;
  return Boolean(policy?.offlineDelivery || policy?.persistent);
}

/** A reachable peer comes first, then an eligible server that can queue the packet. */
export function contactDelivery(contact: DirectContact, sessions: readonly ContactSession[], preferredOrigin: string,
  isCurrent: (route: ContactRoute, session: ContactSession) => boolean) {
  if (contact.blocked) return [];
  return contact.routes.flatMap((route) => {
    const session = contactSession(route, sessions);
    const policy = session?.snapshot.directMessages;
    // A server-local contact has one unproved route. A linked contact only sends through proved routes.
    if (!session || !policy || (!route.proved && linkedContact(contact)) || route.keyChanged || !canSendDirect(session)) return [];
    const online = peerOnline(session, route.peerId);
    if (online ? route.proved && !isCurrent(route, session) : !retainsOffline(session)) return [];
    return [{ route, session, online, policy }];
  }).sort((a, b) => Number(b.online) - Number(a.online) || Number(b.route.origin === preferredOrigin) - Number(a.route.origin === preferredOrigin) ||
    (b.route.lastMessageAt ?? 0) - (a.route.lastMessageAt ?? 0) || a.route.key.localeCompare(b.route.key));
}
