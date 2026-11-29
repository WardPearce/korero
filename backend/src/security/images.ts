export type ImageInfo = { mime: "image/png" | "image/gif" | "image/webp"; width: number; height: number; animated: boolean };

const pngSignature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);

/** Identifies a PNG, GIF or WebP from its bytes and returns null for anything it cannot fully verify. */
export function inspectImage(bytes: Buffer): ImageInfo | null {
  const info = inspectBytes(bytes);
  return info && info.width > 0 && info.height > 0 ? info : null;
}

function inspectBytes(bytes: Buffer): ImageInfo | null {
  if (bytes.length >= 8 && bytes.subarray(0, 8).equals(pngSignature)) return inspectPng(bytes);
  const magic = bytes.toString("ascii", 0, 6);
  if (magic === "GIF87a" || magic === "GIF89a") return inspectGif(bytes);
  if (bytes.length >= 12 && bytes.toString("ascii", 0, 4) === "RIFF" && bytes.toString("ascii", 8, 12) === "WEBP") return inspectWebp(bytes);
  return null;
}

function inspectPng(image: Buffer): ImageInfo | null {
  if (image.length < 45 || image.readUInt32BE(8) !== 13 || image.toString("ascii", 12, 16) !== "IHDR") return null;
  const width = image.readUInt32BE(16);
  const height = image.readUInt32BE(20);
  let animated = false;
  for (let offset = 8; offset + 12 <= image.length;) {
    const size = image.readUInt32BE(offset);
    const end = offset + 8 + size;
    if (end + 4 > image.length ||
        Bun.hash.crc32(image.subarray(offset + 4, end)) !== image.readUInt32BE(end)) return null;
    const type = image.toString("ascii", offset + 4, offset + 8);
    if (type === "acTL") animated = true;
    if (type === "IEND") return size === 0 && end + 4 === image.length ? { mime: "image/png", width, height, animated } : null;
    offset = end + 4;
  }
  return null;
}

function inspectGif(image: Buffer): ImageInfo | null {
  if (image.length < 13) return null;
  const width = image.readUInt16LE(6);
  const height = image.readUInt16LE(8);
  let offset = 13 + (image[10]! & 0x80 ? 3 * 2 ** ((image[10]! & 7) + 1) : 0);
  // Skips a run of data sub-blocks and returns the offset past its zero terminator, or -1 on overrun.
  const skipSubBlocks = (start: number) => {
    let at = start;
    while (at < image.length) {
      const size = image[at]!;
      at += 1 + size;
      if (!size) return at <= image.length ? at : -1;
    }
    return -1;
  };
  let frames = 0;
  while (offset < image.length) {
    const block = image[offset]!;
    if (block === 0x3b) return frames && offset + 1 === image.length ? { mime: "image/gif", width, height, animated: frames > 1 } : null;
    if (block === 0x21) {
      offset = skipSubBlocks(offset + 2);
    } else if (block === 0x2c) {
      if (offset + 10 > image.length) return null;
      const local = image[offset + 9]! & 0x80 ? 3 * 2 ** ((image[offset + 9]! & 7) + 1) : 0;
      frames++;
      offset = skipSubBlocks(offset + 10 + local + 1);
    } else return null;
    if (offset < 0) return null;
  }
  return null;
}

function inspectWebp(image: Buffer): ImageInfo | null {
  if (image.readUInt32LE(4) !== image.length - 8) return null;
  let size: { width: number; height: number } | undefined;
  let animated = false;
  let first = true;
  for (let offset = 12; offset < image.length;) {
    if (offset + 8 > image.length) return null;
    const type = image.toString("ascii", offset, offset + 4);
    const length = image.readUInt32LE(offset + 4);
    const data = offset + 8;
    if (data + length > image.length) return null;
    if (first && type === "VP8X") {
      if (length < 10) return null;
      animated = !!(image[data]! & 0x02);
      size = { width: image.readUIntLE(data + 4, 3) + 1, height: image.readUIntLE(data + 7, 3) + 1 };
    } else if (first && type === "VP8L") {
      if (length < 5 || image[data] !== 0x2f) return null;
      const bits = image.readUInt32LE(data + 1);
      size = { width: (bits & 0x3fff) + 1, height: ((bits >>> 14) & 0x3fff) + 1 };
    } else if (first && type === "VP8 ") {
      if (length < 10 || image[data + 3] !== 0x9d || image[data + 4] !== 0x01 || image[data + 5] !== 0x2a) return null;
      size = { width: image.readUInt16LE(data + 6) & 0x3fff, height: image.readUInt16LE(data + 8) & 0x3fff };
    } else if (first) return null;
    first = false;
    offset = data + length + (length % 2);
    if (offset > image.length) return null;
  }
  return size ? { mime: "image/webp", ...size, animated } : null;
}
