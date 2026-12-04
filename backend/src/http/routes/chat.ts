import { t } from "elysia";
import { fxTwitterApi, LinkPreviews, maxPreviewUrlLength } from "../../modules/link-previews";
import { id } from "../../protocol";
import { InFlight, RateLimit } from "../../security/errors";
import { router, type HttpContext } from "../context";

/** Link previews and preview images that one account may be waiting on at once, so a few slow sites cannot hold every slot. */
const previewsPerAccount = 2;
const imagesPerAccount = 4;

/** Link previews and connection details: chat features too slow for the WebSocket. Files are in `attachments.ts`. */
export function chatRoutes({ config, realtime, bearer }: HttpContext) {
  const linkPreviews = new LinkPreviews(config.messaging.link_previews, { xApi: config.messaging.x_post_previews ? fxTwitterApi : undefined });
  const previewRequests = new RateLimit(config.limits.link_previews_per_minute);
  // A page card can show an image and an icon, and a post several photos.
  const imageRequests = new RateLimit(config.limits.link_previews_per_minute * 4);
  const previewsInFlight = new InFlight(previewsPerAccount);
  const imagesInFlight = new InFlight(imagesPerAccount);
  const connectionInfoRequests = new RateLimit(30);
  const url = t.Object({ url: t.String({ minLength: 8, maxLength: maxPreviewUrlLength }) });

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
    .get("/api/v1/chat/link-preview", ({ request, query }) => {
      const { accountId } = bearer(request);
      previewRequests.take(accountId);
      return previewsInFlight.run(accountId, async () => ({ preview: await linkPreviews.preview(query.url) }));
    }, { query: url })
    // Clients load preview images through the server, so the sites they come from do not learn who is reading.
    .get("/api/v1/chat/link-preview/image", async ({ request, query, set }) => {
      const { accountId } = bearer(request);
      imageRequests.take(accountId);
      const image = await imagesInFlight.run(accountId, () => linkPreviews.image(query.url));
      set.headers["cache-control"] = "private, max-age=3600";
      return image;
    }, { query: url });
}
