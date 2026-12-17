export type ScreenCodec = "h264" | "vp8" | "vp9" | "av1";

/** Picks from the codecs already negotiated by the browser and server. */
export function browserVideoCodec<T extends { mimeType: string }>(codecs: readonly T[] | undefined) {
  const find = (name: ScreenCodec) => codecs?.find(({ mimeType }) => mimeType.toLowerCase() === `video/${name}`);
  // VP8 works across browsers, including builds without an H.264 decoder.
  return find("vp8") ?? find("h264");
}
