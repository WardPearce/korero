import { t } from "elysia";
import { httpBodies, id, maxAttachmentsPerMessage } from "../../protocol";
import { fail, RateLimit } from "../../security/errors";
import { attachmentBodyLimit, readBoundedJson } from "../body";
import { router, type HttpContext } from "../context";

export const attachmentPath = "/api/v1/chat/attachments";
export const directAttachmentPath = "/api/v1/direct/attachments";
/** Upload routes that authenticate first and then read their body against the current attachment limit. */
export const uploadPaths = new Set([attachmentPath, directAttachmentPath]);

const download = {
  params: t.Object({ messageId: id }),
  query: t.Object({ connectionId: id,
    index: t.Optional(t.Numeric({ minimum: 0, maximum: maxAttachmentsPerMessage - 1, multipleOf: 1 })) }),
};

/**
 * Message files for channel and direct messages. They travel over HTTP rather than the WebSocket because of their size.
 * Both kinds share one upload rate limit, one upload at a time per account, and one download rate limit.
 */
export function attachmentRoutes({ config, realtime, bearer }: HttpContext) {
  const { limits } = config;
  const uploads = new RateLimit(limits.attachment_uploads_per_minute);
  const downloads = new RateLimit(limits.attachment_downloads_per_minute);
  /** Accounts with an upload being read. */
  const uploading = new Set<string>();

  /** Authenticates and rate limits before reading the upload. */
  const parseUpload = async ({ request }: { request: Request }) => {
    const { accountId } = bearer(request);
    uploads.take(accountId);
    if (uploading.has(accountId) || uploading.size >= limits.attachment_uploads_concurrent) fail("RATE_LIMITED");
    uploading.add(accountId);
    try {
      return await readBoundedJson(request, attachmentBodyLimit(realtime.attachments.maxBytes), () => realtime.attachments.tooLarge());
    } finally {
      uploading.delete(accountId);
    }
  };

  return router()
    .post(attachmentPath, ({ request, body }) => realtime.attachments.upload(bearer(request), body),
      { body: httpBodies.attachmentUpload, parse: parseUpload })
    .get(`${attachmentPath}/:messageId`, ({ request, params, query }) => {
      const session = bearer(request);
      downloads.take(session.accountId);
      return realtime.attachments.download(session, query.connectionId, params.messageId, query.index ?? 0);
    }, download)
    .post(directAttachmentPath, ({ request, body }) => realtime.direct.uploadAttachment(bearer(request), body),
      { body: httpBodies.directAttachmentUpload, parse: parseUpload })
    .get(`${directAttachmentPath}/:messageId`, ({ request, params, query }) => {
      const session = bearer(request);
      downloads.take(session.accountId);
      return realtime.direct.downloadAttachment(session, query.connectionId, params.messageId, query.index ?? 0);
    }, download);
}
