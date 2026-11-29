import { describe, expect, test } from "bun:test";
import { inspectImage } from "../../src/security/images";

function pngChunk(type: string, data: Buffer = Buffer.alloc(0), badCrc = false) {
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const head = Buffer.alloc(4);
  head.writeUInt32BE(data.length);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE((Bun.hash.crc32(body) ^ (badCrc ? 1 : 0)) >>> 0);
  return Buffer.concat([head, body, crc]);
}

function png(width: number, height: number, options: { animated?: boolean; badCrc?: boolean } = {}) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr.set([8, 6, 0, 0, 0], 8);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    pngChunk("IHDR", ihdr, options.badCrc),
    ...(options.animated ? [pngChunk("acTL", Buffer.alloc(8))] : []),
    pngChunk("IDAT", Buffer.from([1, 2, 3])),
    pngChunk("IEND"),
  ]);
}

function gif(width: number, height: number, frames: number) {
  const header = Buffer.alloc(13);
  header.write("GIF89a", 0, "ascii");
  header.writeUInt16LE(width, 6);
  header.writeUInt16LE(height, 8);
  const frame = Buffer.concat([
    Buffer.from([0x2c, 0, 0, 0, 0, width & 255, width >> 8, height & 255, height >> 8, 0]),
    Buffer.from([2, 2, 0x44, 0x01, 0]),
  ]);
  return Buffer.concat([header, ...Array.from({ length: frames }, () => frame), Buffer.from([0x3b])]);
}

function riff(...chunks: Buffer[]) {
  const body = Buffer.concat([Buffer.from("WEBP", "ascii"), ...chunks]);
  const head = Buffer.alloc(8);
  head.write("RIFF", 0, "ascii");
  head.writeUInt32LE(body.length, 4);
  return Buffer.concat([head, body]);
}

function webpChunk(type: string, data: Buffer) {
  const head = Buffer.alloc(8);
  head.write(type, 0, "ascii");
  head.writeUInt32LE(data.length, 4);
  return Buffer.concat([head, data, data.length % 2 ? Buffer.alloc(1) : Buffer.alloc(0)]);
}

function webpLossless(width: number, height: number) {
  const data = Buffer.alloc(10);
  data[0] = 0x2f;
  data.writeUInt32LE(((width - 1) | ((height - 1) << 14)) >>> 0, 1);
  return riff(webpChunk("VP8L", data));
}

function webpExtended(width: number, height: number, flags: number) {
  const data = Buffer.alloc(10);
  data[0] = flags;
  data.writeUIntLE(width - 1, 4, 3);
  data.writeUIntLE(height - 1, 7, 3);
  return riff(webpChunk("VP8X", data));
}

describe("inspectImage", () => {
  test("png still", () => {
    expect(inspectImage(png(16, 16))).toEqual({ mime: "image/png", width: 16, height: 16, animated: false });
  });
  test("png animated", () => {
    expect(inspectImage(png(16, 16, { animated: true }))?.animated).toBe(true);
  });
  test("png bad crc", () => {
    expect(inspectImage(png(16, 16, { badCrc: true }))).toBeNull();
  });
  test("gif still", () => {
    expect(inspectImage(gif(32, 20, 1))).toEqual({ mime: "image/gif", width: 32, height: 20, animated: false });
  });
  test("gif animated", () => {
    expect(inspectImage(gif(32, 20, 2))?.animated).toBe(true);
  });
  test("gif truncated", () => {
    expect(inspectImage(gif(32, 20, 1).subarray(0, 8))).toBeNull();
    expect(inspectImage(gif(32, 20, 1).subarray(0, 20))).toBeNull();
  });
  test("webp VP8L", () => {
    expect(inspectImage(webpLossless(300, 200))).toEqual({ mime: "image/webp", width: 300, height: 200, animated: false });
  });
  test("webp VP8X animated", () => {
    expect(inspectImage(webpExtended(64, 64, 0x02))).toEqual({ mime: "image/webp", width: 64, height: 64, animated: true });
  });
  test("webp RIFF size mismatch", () => {
    expect(inspectImage(Buffer.concat([webpLossless(300, 200), Buffer.from([0])]))).toBeNull();
  });
  test("svg/html bytes", () => {
    expect(inspectImage(Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"></svg>'))).toBeNull();
    expect(inspectImage(Buffer.from("<!doctype html><html></html>"))).toBeNull();
  });
  test("zero width", () => {
    expect(inspectImage(png(0, 16))).toBeNull();
    expect(inspectImage(gif(0, 16, 1))).toBeNull();
  });
});
