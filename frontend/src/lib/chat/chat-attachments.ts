import { t } from "#lib/i18n";
import { downloadFile } from "../download-file";
import { apiFor, requestError } from "../connection/client";
import { decryptDirectAttachment, directAttachmentName, encryptDirectAttachment, type DirectAttachment, type DirectPacket } from "./direct-crypto";
import { audioType, mediaType } from "./embeds";

/** Where one message's files come from, so channel and direct message files render with the same components. */
export interface AttachmentSource {
  /** Identifies the message's files across renders, for effects and the preview cache. */
  readonly key: string;
  /** Fetches a file's plaintext bytes by its index in the message. */
  bytes(index: number): Promise<Uint8Array<ArrayBuffer>>;
}

/** An attached file: its message's source, its index there and its name. */
export type AttachmentRef = { source: AttachmentSource; index: number; name: string };

function base64(data: Blob) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",", 2)[1]!);
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(data);
  });
}

function decodeBase64(value: string) {
  const binary = atob(value);
  const bytes = new Uint8Array(binary.length);
  for (let offset = 0; offset < binary.length; offset++) bytes[offset] = binary.charCodeAt(offset);
  return bytes;
}

function fileData(result: { data: { data?: unknown } | null; error: unknown }) {
  if (result.error) throw requestError(result.error);
  if (typeof result.data?.data !== "string") throw new Error(t("errors.invalidAttachment"));
  return decodeBase64(result.data.data);
}

/** Sends one channel message carrying every file in `files`, in order. */
export async function uploadAttachments(origin: string, connectionId: string, channelId: string, text: string, files: File[], html?: string,
  extra: { replyTo?: string; mentions?: { accounts?: string[]; roles?: string[] } } = {}) {
  const encoded = await Promise.all(files.map(async (file) => ({ name: file.name, data: await base64(file) })));
  const result = await apiFor(origin).chat.attachments.post({ connectionId, channelId, text, html, files: encoded, ...extra });
  if (result.error) throw requestError(result.error);
}

/** A channel message's files, as the server stores them. */
export function channelAttachments(origin: string, connectionId: string, messageId: string): AttachmentSource {
  return {
    key: `channel ${origin} ${messageId}`,
    async bytes(index) {
      return fileData(await apiFor(origin).chat.attachments({ messageId }).get({ query: { connectionId, ...(index ? { index } : {}) } }));
    },
  };
}

/** A direct message's files. The server holds only ciphertext; the keys come from the decrypted message. */
export function directAttachments(origin: string, connectionId: string, messageId: string, files: readonly DirectAttachment[]): AttachmentSource {
  return {
    key: `direct ${origin} ${messageId}`,
    async bytes(index) {
      const file = files[index];
      if (!file) throw new Error(t("errors.invalidAttachment"));
      const data = fileData(await apiFor(origin).direct.attachments({ messageId }).get({ query: { connectionId, ...(index ? { index } : {}) } }));
      try {
        return await decryptDirectAttachment(file.key, data);
      } catch {
        throw new Error(t("errors.invalidAttachment"));
      }
    },
  };
}

/** Files encrypted for one direct message: the entries its content lists and the ciphertext to upload. */
export type SealedAttachments = { attachments: DirectAttachment[]; data: Uint8Array<ArrayBuffer>[] };

/** Encrypts each file under its own key, in order. */
export async function sealAttachments(files: readonly File[]): Promise<SealedAttachments> {
  const sealed = await Promise.all(files.map(async (file) => {
    const { key, data } = await encryptDirectAttachment(new Uint8Array(await file.arrayBuffer()));
    return { attachment: { name: directAttachmentName(file.name), size: file.size, key }, data };
  }));
  return { attachments: sealed.map(({ attachment }) => attachment), data: sealed.map(({ data }) => data) };
}

/** Sends a direct message packet with its encrypted files. */
export async function uploadDirectAttachments(origin: string, connectionId: string, packet: DirectPacket, data: readonly Uint8Array<ArrayBuffer>[]) {
  const files = await Promise.all(data.map(async (bytes) => ({ data: await base64(new Blob([bytes])) })));
  const result = await apiFor(origin).direct.attachments.post({ connectionId, ...packet, files });
  if (result.error) throw requestError(result.error);
  return result.data;
}

export async function downloadAttachment(file: AttachmentRef) {
  const bytes = await file.source.bytes(file.index);
  await downloadFile(file.name, new Blob([bytes], { type: "application/octet-stream" }));
}

/** Previewed attachments, least recently used first. Components make their own object URLs from these. */
const previews = new Map<string, Promise<Blob>>();
const previewLimit = 40;

/** Loads an image, video or audio attachment with its media type, reusing a recent download of the same file. */
export function attachmentPreview(file: AttachmentRef) {
  const type = mediaType(file.name) ?? audioType(file.name);
  if (!type) return Promise.reject(new Error(t("errors.invalidAttachment")));
  const key = `${file.source.key} ${file.index}`;
  const cached = previews.get(key);
  if (cached) {
    previews.delete(key);
    previews.set(key, cached);
    return cached;
  }
  const blob = file.source.bytes(file.index).then((bytes) => new Blob([bytes], { type }));
  blob.catch(() => { if (previews.get(key) === blob) previews.delete(key); });
  while (previews.size >= previewLimit) previews.delete(previews.keys().next().value!);
  previews.set(key, blob);
  return blob;
}
