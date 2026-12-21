import { getSchemaValidator, t } from "elysia";
import type { Session } from "../../modules/auth";
import { attachmentBodyLimit, directAttachmentOverhead, httpBodies, id, maxAttachmentsPerMessage } from "../../protocol";
import { fail, ProtocolError, RateLimit } from "../../security/errors";
import { AttachmentUploads } from "../attachment-uploads";
import { readBoundedJson } from "../body";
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
type UploadSchema = typeof httpBodies.attachmentUpload | typeof httpBodies.directAttachmentUpload;
// Mark parsing complete so the handler can read and validate the body under its upload reservation.
const uploadBody = { parse: () => ({}) };

/**
 * Message files for channel and direct messages. They travel over HTTP rather than the WebSocket because of their size.
 * Both kinds share upload and download rate limits and a budget for in-flight upload bodies.
 */
export function attachmentRoutes({ config, realtime, bearer }: HttpContext) {
  const { limits } = config;
  const uploadRate = new RateLimit(limits.attachment_uploads_per_minute);
  // Both routes share the encoded body budget of one maximum-sized direct attachment upload.
  const uploads = new AttachmentUploads(limits.attachment_uploads_concurrent,
    () => attachmentBodyLimit(realtime.attachments.maxBytes + directAttachmentOverhead));
  const downloads = new RateLimit(limits.attachment_downloads_per_minute);

  function upload<Schema extends UploadSchema, Result>(schema: Schema, fileOverhead: number,
    authorize: (session: Session) => void, save: (session: Session, body: Schema["static"]) => Result) {
    const validator = getSchemaValidator(schema, { normalize: false })!;
    return ({ request }: { request: Request }) => {
      const session = bearer(request);
      uploadRate.take(session.accountId);
      return uploads.run(session.accountId, async (onBytes) => {
        authorize(session);
        const limit = attachmentBodyLimit(realtime.attachments.maxBytes + fileOverhead);
        let body: unknown;
        try { body = await readBoundedJson(request, limit, () => fail("LIMIT"), { onBytes }); }
        catch (error) {
          if (error instanceof ProtocolError) throw error;
          fail("INVALID_REQUEST");
        }
        if (!validator.Check(body)) fail("INVALID_REQUEST");
        // The session, connection and destination access can change while the body arrives.
        return save(bearer(request), body as Schema["static"]);
      });
    };
  }

  return router()
    .post(attachmentPath, upload(httpBodies.attachmentUpload, 0,
      (session) => realtime.attachments.requireUploadAccess(session),
      (session, body) => realtime.attachments.upload(session, body)), uploadBody)
    .get(`${attachmentPath}/:messageId`, ({ request, params, query }) => {
      const session = bearer(request);
      downloads.take(session.accountId);
      return realtime.attachments.download(session, query.connectionId, params.messageId, query.index ?? 0);
    }, download)
    .post(directAttachmentPath, upload(httpBodies.directAttachmentUpload, directAttachmentOverhead,
      (session) => realtime.direct.requireUploadAccess(session),
      (session, body) => realtime.direct.uploadAttachment(session, body)), uploadBody)
    .get(`${directAttachmentPath}/:messageId`, ({ request, params, query }) => {
      const session = bearer(request);
      downloads.take(session.accountId);
      return realtime.direct.downloadAttachment(session, query.connectionId, params.messageId, query.index ?? 0);
    }, download);
}
