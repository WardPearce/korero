import { t } from "elysia";
import { httpBodies, id } from "../../protocol";
import { RateLimit } from "../../security/errors";
import { emojiBodyLimit, readJson } from "../body";
import { router, type HttpContext } from "../context";

export const emojiPath = "/api/v1/emojis";

/** Uploading custom emoji and stickers, and fetching the catalog and images. Renaming and deleting go over the WebSocket. */
export function emojiRoutes({ config, realtime, bearer }: HttpContext) {
  const uploads = new RateLimit(config.limits.custom_emoji_uploads_per_minute);
  const downloads = new RateLimit(600);

  return router()
    .post(emojiPath, ({ request, body }) => realtime.emojis.upload(bearer(request), body), {
      body: httpBodies.customEmojiUpload,
      // Authenticate and rate limit before reading the upload.
      parse: ({ request }) => {
        uploads.take(bearer(request).accountId);
        return readJson(request, emojiBodyLimit(config.limits));
      },
    })
    .get(emojiPath, ({ request }) => {
      downloads.take(bearer(request).accountId);
      return { customEmojis: realtime.emojis.catalog() };
    })
    .get(`${emojiPath}/:id`, ({ request, set, params }) => {
      downloads.take(bearer(request).accountId);
      set.headers["cache-control"] = "private, max-age=31536000, immutable";
      return realtime.emojis.image(params.id);
    }, { params: t.Object({ id }) });
}
