import { t } from "elysia";
import { httpBodies, id } from "../../protocol";
import { RateLimit } from "../../security/errors";
import { pictureBodyLimit, readJson } from "../body";
import { router, type HttpContext } from "../context";

export const picturePath = "/api/v1/account/picture";

/** The signed-in account: its name, profile picture and sessions, and deleting it. */
export function accountRoutes({ auth, bearer, realtime }: HttpContext) {
  const pictureUpdates = new RateLimit(10);
  const pictureDownloads = new RateLimit(300);

  return router()
    .get("/api/v1/account", ({ request }) => auth.account(bearer(request).accountId))
    .patch("/api/v1/account", ({ request, body }) => auth.updateAccount(bearer(request).accountId, body.displayName.trim()),
      { body: httpBodies.account })
    // Deletes the account and everything it sent on this server. Banned accounts cannot authenticate to reach it.
    .delete("/api/v1/account", ({ request }) => {
      realtime.deleteAccount(bearer(request).accountId);
      return {};
    })
    .patch(picturePath, ({ request, body }) => auth.updateProfilePicture(bearer(request).accountId, body.data), {
      body: httpBodies.profilePicture,
      // Authenticate and rate limit before reading the upload.
      parse: ({ request }) => {
        pictureUpdates.take(bearer(request).accountId);
        return readJson(request, pictureBodyLimit);
      },
    })
    .get(`${picturePath}/:accountId`, ({ request, params }) => {
      pictureDownloads.take(bearer(request).accountId);
      return auth.profilePicture(params.accountId);
    }, { params: t.Object({ accountId: id }) })
    .get("/api/v1/account/sessions", ({ request }) => auth.listSessions(bearer(request)))
    .delete("/api/v1/account/sessions/:id", ({ request, params }) => {
      auth.revoke(bearer(request).accountId, params.id);
      return {};
    }, { params: t.Object({ id }) });
}
