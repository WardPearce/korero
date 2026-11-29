import { t } from "#lib/i18n";
import { downloadFile } from "../download-file";
import { apiFor, requestError, type Message } from "../connection/client";
import { mediaType } from "./embeds";

export async function uploadAttachment(origin: string, connectionId: string, channelId: string, text: string, file: File, html?: string,
  extra: { replyTo?: string; mentions?: { accounts?: string[]; roles?: string[] } } = {}) {
  const data = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",", 2)[1]!);
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
  const result = await apiFor(origin).chat.attachments.post({
    connectionId, channelId, text, html, name: file.name, data, ...extra,
  });
  if (result.error) throw requestError(result.error);
}

async function attachmentBytes(origin: string, connectionId: string, messageId: string) {
  const result = await apiFor(origin).chat.attachments({ messageId }).get({ query: { connectionId } });
  if (result.error) throw requestError(result.error);
  if (!result.data || !("data" in result.data)) throw new Error(t("errors.invalidAttachment"));
  const binary = atob(result.data.data);
  const bytes = new Uint8Array(binary.length);
  for (let offset = 0; offset < binary.length; offset++) bytes[offset] = binary.charCodeAt(offset);
  return bytes;
}

export async function downloadAttachment(origin: string, connectionId: string, message: Message) {
  if (!message.attachment) return;
  const bytes = await attachmentBytes(origin, connectionId, message.id);
  await downloadFile(message.attachment.name, new Blob([bytes], { type: "application/octet-stream" }));
}

/** Previewed attachments, least recently used first. Components make their own object URLs from these. */
const previews = new Map<string, Promise<Blob>>();
const previewLimit = 40;

/** Loads an image or video attachment with its media type, reusing a recent download of the same message. */
export function attachmentPreview(origin: string, connectionId: string, message: Pick<Message, "id" | "attachment">) {
  const type = message.attachment && mediaType(message.attachment.name);
  if (!type) return Promise.reject(new Error(t("errors.invalidAttachment")));
  const key = `${origin} ${message.id}`;
  const cached = previews.get(key);
  if (cached) {
    previews.delete(key);
    previews.set(key, cached);
    return cached;
  }
  const blob = attachmentBytes(origin, connectionId, message.id).then((bytes) => new Blob([bytes], { type }));
  blob.catch(() => { if (previews.get(key) === blob) previews.delete(key); });
  while (previews.size >= previewLimit) previews.delete(previews.keys().next().value!);
  previews.set(key, blob);
  return blob;
}
