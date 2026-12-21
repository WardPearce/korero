import type { Config } from "../config";
import { attachmentDataLength, maxProfilePictureBytes } from "../protocol";
import { fail } from "../security/errors";

/** Default limit for JSON request bodies. */
export const requestBodyLimit = 393728;

/** The largest upload either custom emoji kind allows, plus the JSON around it. */
export const emojiBodyLimit = (limits: Config["limits"]) =>
  attachmentDataLength(Math.max(limits.custom_emoji_bytes, limits.custom_sticker_bytes)) + 256;

export const pictureBodyLimit = attachmentDataLength(maxProfilePictureBytes) + 256;

/**
 * Parses a JSON body, counting bytes as they arrive rather than trusting `content-length`.
 * Calls `tooLarge` as soon as the body passes `limit`, and `onBytes` before buffering each chunk.
 */
export async function readBoundedJson(request: Request, limit: number, tooLarge: () => never,
  { allowEmpty = false, onBytes }: { allowEmpty?: boolean; onBytes?: (bytes: number) => void } = {}) {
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
      if (length > limit) tooLarge();
      onBytes?.(value.byteLength);
      body += decoder.decode(value, { stream: true });
    }
    body += decoder.decode();
    return allowEmpty && !body.trim() ? {} : JSON.parse(body);
  } catch (error) {
    void reader.cancel().catch(() => {});
    throw error;
  } finally {
    reader.releaseLock();
  }
}

/** Reads a body bounded by `limit`, failing with `LIMIT` when it is larger. */
export const readJson = (request: Request, limit: number) => readBoundedJson(request, limit, () => fail("LIMIT"));
