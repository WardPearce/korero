import { maxProfilePictureBytes } from "../../protocol";
import { ProtocolError } from "../../security/errors";

const pngSignature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
const maxSide = 192;

/**
 * Decodes a base64 profile picture and checks it is a well-formed PNG of at most 192 pixels per side:
 * every chunk's CRC must match, there must be image data, and nothing may follow the end chunk.
 */
export function decodeProfilePicture(encoded: string) {
  const image = Buffer.from(encoded, "base64");
  const invalid = () => { throw new ProtocolError("INVALID_REQUEST", "Use a PNG profile picture up to 192 pixels per side."); };
  if (image.length > maxProfilePictureBytes || image.length < 45 || image.toString("base64") !== encoded ||
      !image.subarray(0, 8).equals(pngSignature) || image.readUInt32BE(8) !== 13 ||
      image.toString("ascii", 12, 16) !== "IHDR") return invalid();
  const width = image.readUInt32BE(16);
  const height = image.readUInt32BE(20);
  if (!width || !height || width > maxSide || height > maxSide) return invalid();
  let hasImageData = false;
  for (let offset = 8; offset + 12 <= image.length;) {
    const size = image.readUInt32BE(offset);
    const end = offset + 8 + size;
    if (end + 4 > image.length ||
        Bun.hash.crc32(image.subarray(offset + 4, end)) !== image.readUInt32BE(end)) return invalid();
    const type = image.toString("ascii", offset + 4, offset + 8);
    if (type === "IDAT" && size > 0) hasImageData = true;
    if (type === "IEND") return hasImageData && size === 0 && end + 4 === image.length ? image : invalid();
    offset = end + 4;
  }
  return invalid();
}
