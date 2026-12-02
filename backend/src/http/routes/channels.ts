import { t } from "elysia";
import { httpBodies, id } from "../../protocol";
import { router, type HttpContext } from "../context";

/** Channel ordering and per-channel role permissions. Other channel changes go over the WebSocket. */
export function channelRoutes({ realtime, bearer }: HttpContext) {
  return router()
    .get("/api/v1/channels/:id/permissions", ({ request, params }) =>
      realtime.channelPermissions.table(bearer(request).accountId, params.id), { params: t.Object({ id }) })
    .patch("/api/v1/channels/:id/permissions", ({ request, params, body }) =>
      realtime.channelPermissions.update(bearer(request).accountId, params.id, body),
      { params: t.Object({ id }), body: httpBodies.channelPermissions })
    .patch("/api/v1/channels/order", ({ request, body }) =>
      realtime.channels.reorder(bearer(request).accountId, body), { body: httpBodies.channelOrder });
}
