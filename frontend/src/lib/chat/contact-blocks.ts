import { directRequest } from "#lib/connection/client";
import { contactSession, type ContactRoute, type ContactSession } from "./contact-routes";
import { acknowledgeContactUnblock, reconcileContactBlock } from "./direct-archive";

/**
 * Keeps each server's block list in step with the blocks stored on contacts, which follow the
 * contact across every server it is reached through.
 */
export function contactBlockSync(context: {
  routes: () => readonly ContactRoute[];
  sessions: () => readonly ContactSession[];
  /** Whether `connectionId` is still the live connection to `origin`. */
  current: (origin: string, connectionId: string) => boolean;
  onerror: (cause: unknown) => void;
}) {
  const pending = new Map<string, boolean>();

  function sync(routes: readonly ContactRoute[], sessions: readonly ContactSession[]) {
    for (const route of routes) {
      const session = contactSession(route, sessions);
      const blockedAccounts = session?.snapshot.directMessages?.blockedAccounts;
      if (!session || !blockedAccounts || route.blocked === undefined) continue;
      const { connectionId } = session.snapshot;
      const key = JSON.stringify([route.key, connectionId]);
      if (pending.has(key)) continue;
      const blocked = route.blocked;
      const serverBlocked = blockedAccounts.includes(route.peerId);
      if (blocked && (route.blockConfirmed || serverBlocked)) {
        if (Boolean(route.blockConfirmed) !== serverBlocked) void reconcileContactBlock(route, serverBlocked).catch(() => {});
        continue;
      }
      const request = directRequest(connectionId, "direct.block", { accountId: route.peerId, blocked });
      pending.set(key, blocked);
      void request.then(() => {
        if (!blocked) return acknowledgeContactUnblock(route);
      }).catch((cause) => {
        if (context.current(route.origin, connectionId)) context.onerror(cause);
      }).finally(() => {
        pending.delete(key);
        const latest = context.routes().find((candidate) => candidate.key === route.key);
        if (latest?.blocked !== undefined && latest.blocked !== blocked) sync([latest], context.sessions());
      });
    }
  }

  return sync;
}
