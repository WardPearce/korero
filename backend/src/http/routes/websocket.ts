import { RateLimit } from "../../security/errors";
import { normalizeIp } from "../client-address";
import { router, type HttpContext } from "../context";

/** The realtime WebSocket. Clients authenticate on it with a ticket from `/api/v1/auth/connection-ticket`. */
export function websocketRoutes({ config, realtime, clients }: HttpContext) {
  const upgrades = new RateLimit(config.limits.upgrades_per_minute);

  return router()
    .ws("/api/v1/ws", {
      upgrade: ({ request }) => { upgrades.take(clients.of(request)); },
      open: (ws) => realtime.open(ws.id, ws, clients.resolve(ws.data.request, normalizeIp(ws.remoteAddress))),
      message: (ws, message) => realtime.receive(ws.id, message),
      close: (ws) => realtime.closed(ws.id),
    });
}
