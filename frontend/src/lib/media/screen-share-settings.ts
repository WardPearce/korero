/** Per-device choices for sharing your screen or camera. */

export type ScreenShareCodec = "h264" | "vp8";

export interface ScreenShareSettings {
  /**
   * Video codec to send. H.264 is the default because browsers can encode it on the graphics card,
   * which keeps up while a game loads the CPU. VP8 plays on every browser but is usually encoded in software.
   */
  codec: ScreenShareCodec;
  /** Hide your own share's preview while Korero is in the background. The share keeps streaming. */
  hidePreviewInBackground: boolean;
}

export function defaultScreenShareSettings(): ScreenShareSettings {
  return { codec: "h264", hidePreviewInBackground: true };
}

const storageKey = "korero:screen-share-settings";

export function readScreenShareSettings(storage: Pick<Storage, "getItem"> = localStorage): ScreenShareSettings {
  const defaults = defaultScreenShareSettings();
  try {
    const saved = JSON.parse(storage.getItem(storageKey) ?? "null") as Record<string, unknown> | null;
    if (!saved || typeof saved !== "object") return defaults;
    return {
      codec: saved.codec === "vp8" ? "vp8" : defaults.codec,
      hidePreviewInBackground: saved.hidePreviewInBackground !== false,
    };
  } catch {
    return defaults;
  }
}

export function saveScreenShareSettings(value: ScreenShareSettings, storage: Pick<Storage, "setItem"> = localStorage) {
  try {
    storage.setItem(storageKey, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}

/**
 * The codec to send from the ones this browser can send to the server: the preferred one, else the other.
 * Older servers offer only VP8, and some browsers cannot encode H.264.
 */
export function preferredVideoCodec<T extends { mimeType: string }>(codecs: readonly T[] | undefined, codec: ScreenShareCodec) {
  const find = (name: ScreenShareCodec) => codecs?.find(({ mimeType }) => mimeType.toLowerCase() === `video/${name}`);
  return find(codec) ?? find(codec === "h264" ? "vp8" : "h264");
}

/**
 * The codec a share sends with. End-to-end encrypted channels always send VP8, whose frame layout the frame cipher
 * leaves readable for the server, so the result is undefined if this browser can't send VP8.
 */
export function sendVideoCodec<T extends { mimeType: string }>(codecs: readonly T[] | undefined, codec: ScreenShareCodec, e2ee: boolean) {
  if (e2ee) return codecs?.find(({ mimeType }) => mimeType.toLowerCase() === "video/vp8");
  return preferredVideoCodec(codecs, codec);
}
