import { httpBodies } from "../../protocol";
import { ProtocolError } from "../../security/errors";
import { router, type HttpContext } from "../context";

/** Signing in with a device identity, registering, sessions, and first-owner setup. */
export function authRoutes({ auth, info, clients, bearer, limitAuth }: HttpContext) {
  return router()
    .post("/api/v1/auth/identity/challenge", ({ request, body }) => {
      const client = limitAuth(request);
      return auth.challengeIdentity(client, info.serverId, body.operation, body.publicKey, body.deviceName, body.origin);
    }, { body: httpBodies.identityChallenge })
    .post("/api/v1/auth/identity/login", ({ request, body }) => {
      limitAuth(request);
      return auth.loginIdentity(clients.of(request), info.serverId, body.id, body.signature, body.password);
    }, { body: httpBodies.identityProof })
    .post("/api/v1/auth/register", async ({ request, body, set }) => {
      limitAuth(request, true);
      const identity = auth.proveEnrollment(info.serverId, "register", body.deviceName, body.identity);
      const result = await auth.register(clients.of(request), body.displayName.trim(), body.deviceName.trim(), identity, body.invitation, body.password);
      set.status = 201;
      return result;
    }, { body: httpBodies.register })
    .post("/api/v1/auth/refresh", ({ request, body }) => auth.refresh(body.refreshToken, () => limitAuth(request)),
      { body: httpBodies.refresh })
    .post("/api/v1/auth/logout", ({ request }) => {
      const session = bearer(request);
      auth.revoke(session.accountId, session.id);
      return {};
    })
    .post("/api/v1/auth/logout-all", ({ request }) => {
      const session = bearer(request);
      auth.revoke(session.accountId);
      return {};
    })
    .post("/api/v1/auth/connection-ticket", ({ request }) => {
      let session;
      try { session = bearer(request); }
      catch (error) {
        // Failed tickets count as sign-in attempts so stolen tokens cannot be probed freely.
        if (error instanceof ProtocolError && error.code === "AUTH_FAILED") limitAuth(request);
        throw error;
      }
      return auth.ticket(session);
    })
    .post("/api/v1/admin/bootstrap", async ({ request, body, set }) => {
      limitAuth(request);
      const identity = auth.proveEnrollment(info.serverId, "bootstrap", body.deviceName, body.identity);
      const result = await auth.bootstrap(clients.of(request), body.token, body.displayName.trim(), body.deviceName.trim(), identity, body.password);
      set.status = 201;
      return result;
    }, { body: httpBodies.bootstrap });
}
