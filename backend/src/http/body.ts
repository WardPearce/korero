import type { Config } from "../config";
import { attachmentDataLength, maxAttachmentsPerMessage, maxProfilePictureBytes } from "../protocol";
import { fail } from "../security/errors";

/** Default limit for JSON request bodies. */
export const requestBodyLimit = 393728;

/**
 * One upload carries up to `maxAttachmentsPerMessage` files of `bytes` each, plus the caption and file names.
 * Allows for worst-case JSON escaping of the caption, formatting and filename.
 */
export const attachmentBodyLimit = (bytes: number) => attachmentDataLength(bytes) * maxAttachmentsPerMessage + 262144;

/** The largest upload either custom emoji kind allows, plus the JSON around it. */
export const emojiBodyLimit = (limits: Config["limits"]) =>
  attachmentDataLength(Math.max(limits.custom_emoji_bytes, limits.custom_sticker_bytes)) + 256;

export const pictureBodyLimit = attachmentDataLength(maxProfilePictureBytes) + 256;

/**
 * Parses a JSON body, counting bytes as they arrive rather than trusting `content-length`.
 * Calls `tooLarge` as soon as the body passes `limit`.
 */
export async function readBoundedJson(request: Request, limit: number, tooLarge: () => never, allowEmpty = false) {
  if (Number(request.headers.get("content-length")) > limit) tooLarge();
  if (!request.body && allowEmpty) return {};
  const reader = request.body?.getReader() ?? fail("INVALID_REQUEST");
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let length = 0;
  let body = "";
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      length += value.byteLength;
      if (length > limit) {
        void reader.cancel().catch(() => {});
        tooLarge();
      }
      body += decoder.decode(value, { stream: true });
    }
    body += decoder.decode();
    return allowEmpty && !body.trim() ? {} : JSON.parse(body);
  } finally {
    reader.releaseLock();
  }
}

/** Reads a body bounded by `limit`, failing with `LIMIT` when it is larger. */
export const readJson = (request: Request, limit: number) => readBoundedJson(request, limit, () => fail("LIMIT"));
