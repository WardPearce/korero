import { t } from "elysia";
import { fxTwitterApi, LinkPreviews, maxPreviewUrlLength } from "../../modules/link-previews";
import { id } from "../../protocol";
import { RateLimit } from "../../security/errors";
import { router, type HttpContext } from "../context";

/** Link previews and connection details: chat features too slow for the WebSocket. Files are in `attachments.ts`. */
export function chatRoutes({ config, realtime, bearer }: HttpContext) {
  const previewRequests = new RateLimit(config.limits.link_previews_per_minute);
  const connectionInfoRequests = new RateLimit(30);
  const linkPreviews = new LinkPreviews(config.messaging.link_previews,
    { xApi: config.messaging.x_post_previews ? fxTwitterApi : undefined });

  return router()
    .get("/api/v1/connections/:id", ({ request, params }) => {
      const session = bearer(request);
      connectionInfoRequests.take(session.accountId);
      return realtime.connectionInfo(session, params.id);
    }, {
      params: t.Object({ id }),
      response: { 200: t.Object({
        displayName: t.String(), channelName: t.Nullable(t.String()),
        connectedSeconds: t.Integer({ minimum: 0 }), latencyMs: t.Nullable(t.Integer({ minimum: 0 })),
      }, { additionalProperties: false }) },
    })
    .get("/api/v1/chat/link-preview", async ({ request, query }) => {
      previewRequests.take(bearer(request).accountId);
      return { preview: await linkPreviews.preview(query.url) };
    }, { query: t.Object({ url: t.String({ minLength: 8, maxLength: maxPreviewUrlLength }) }) });
}
