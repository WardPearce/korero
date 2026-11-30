import { t } from "#lib/i18n";
import { downloadFile } from "../download-file";
import { apiFor, requestError } from "../connection/client";
import { mediaType } from "./embeds";

/** An attached file's place in its message: the message ID and the file's index there. */
export type AttachmentRef = { messageId: string; index: number; name: string };

function base64(file: File) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",", 2)[1]!);
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
}

/** Sends one channel message carrying every file in `files`, in order. */
export async function uploadAttachments(origin: string, connectionId: string, channelId: string, text: string, files: File[], html?: string,
  extra: { replyTo?: string; mentions?: { accounts?: string[]; roles?: string[] } } = {}) {
  const encoded = await Promise.all(files.map(async (file) => ({ name: file.name, data: await base64(file) })));
  const result = await apiFor(origin).chat.attachments.post({ connectionId, channelId, text, html, files: encoded, ...extra });
  if (result.error) throw requestError(result.error);
}

async function attachmentBytes(origin: string, connectionId: string, { messageId, index }: AttachmentRef) {
  const result = await apiFor(origin).chat.attachments({ messageId }).get({ query: { connectionId, ...(index ? { index } : {}) } });
  if (result.error) throw requestError(result.error);
  if (!result.data || !("data" in result.data)) throw new Error(t("errors.invalidAttachment"));
  const binary = atob(result.data.data);
  const bytes = new Uint8Array(binary.length);
  for (let offset = 0; offset < binary.length; offset++) bytes[offset] = binary.charCodeAt(offset);
  return bytes;
}

export async function downloadAttachment(origin: string, connectionId: string, file: AttachmentRef) {
  const bytes = await attachmentBytes(origin, connectionId, file);
  await downloadFile(file.name, new Blob([bytes], { type: "application/octet-stream" }));
}

/** Previewed attachments, least recently used first. Components make their own object URLs from these. */
const previews = new Map<string, Promise<Blob>>();
const previewLimit = 40;

/** Loads an image or video attachment with its media type, reusing a recent download of the same file. */
export function attachmentPreview(origin: string, connectionId: string, file: AttachmentRef) {
  const type = mediaType(file.name);
  if (!type) return Promise.reject(new Error(t("errors.invalidAttachment")));
  const key = `${origin} ${file.messageId} ${file.index}`;
  const cached = previews.get(key);
  if (cached) {
    previews.delete(key);
    previews.set(key, cached);
    return cached;
  }
  const blob = attachmentBytes(origin, connectionId, file).then((bytes) => new Blob([bytes], { type }));
  blob.catch(() => { if (previews.get(key) === blob) previews.delete(key); });
  while (previews.size >= previewLimit) previews.delete(previews.keys().next().value!);
  previews.set(key, blob);
  return blob;
}
