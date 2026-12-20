import { httpBodies } from "../../protocol";
import { ProtocolError } from "../../security/errors";
import { router, type HttpContext } from "../context";

/** Signing in with a device identity, registering, sessions, and first-owner setup. */
export function authRoutes({ auth, info, realtime, bearer, limitAuth, authenticated }: HttpContext) {
  return router()
    .post("/api/v1/auth/identity/challenge", ({ request, body }) => {
      const client = limitAuth(request);
      return auth.challengeIdentity(client, info.serverId, body.operation, body.publicKey, body.deviceName, body.origin);
    }, { body: httpBodies.identityChallenge })
    .post("/api/v1/auth/identity/login", async ({ request, body }) => {
      const { address } = limitAuth(request);
      const result = await auth.loginIdentity(address, info.serverId, body.id, body.signature, body.password);
      authenticated(request);
      return result;
    }, { body: httpBodies.identityProof })
    // Deletes the account behind a signed `delete` challenge, including a banned one, which keeps only its ban.
    .post("/api/v1/auth/identity/delete", ({ request, body }) => {
      limitAuth(request);
      realtime.deleteAccount(auth.proveDeletion(info.serverId, body.id, body.signature));
      return {};
    }, { body: httpBodies.identityDeletion })
    .post("/api/v1/auth/work", async ({ request }) => {
      // Issuing costs a key derivation, so only real challenges draw on the sign-in budget.
      if (auth.registrationWork.required) limitAuth(request);
      return { challenge: await auth.registrationWork.challenge() };
    })
    .post("/api/v1/auth/register", async ({ request, body, set }) => {
      const { address } = limitAuth(request, true);
      await auth.registrationWork.verify(body.work);
      const identity = auth.proveEnrollment(info.serverId, "register", body.deviceName, body.identity);
      const result = await auth.register(address, body.displayName.trim(), body.deviceName.trim(), identity, body.invitation, body.password);
      authenticated(request);
      set.status = 201;
      return result;
    }, { body: httpBodies.register })
    .post("/api/v1/auth/refresh", ({ request, body }) => {
      const credentials = auth.refresh(body.refreshToken, () => limitAuth(request));
      authenticated(request);
      return credentials;
    }, { body: httpBodies.refresh })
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
      const ticket = auth.ticket(session);
      authenticated(request);
      return ticket;
    })
    .post("/api/v1/admin/bootstrap", async ({ request, body, set }) => {
      const { address } = limitAuth(request);
      const identity = auth.proveEnrollment(info.serverId, "bootstrap", body.deviceName, body.identity);
      const result = await auth.bootstrap(address, body.token, body.displayName.trim(), body.deviceName.trim(), identity, body.password);
      authenticated(request);
      set.status = 201;
      return result;
    }, { body: httpBodies.bootstrap });
}
