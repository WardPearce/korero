import { describe, expect, test } from "bun:test";
import { defaultScreenShareSettings, preferredVideoCodec, readScreenShareSettings, saveScreenShareSettings } from "../src/lib/media/screen-share-settings";

const storageWith = (value: unknown) => ({ getItem: () => (value === undefined ? null : JSON.stringify(value)) });

describe("screen share settings", () => {
  test("default to H.264 with the background preview hidden", () => {
    expect(readScreenShareSettings(storageWith(undefined))).toEqual({ codec: "h264", hidePreviewInBackground: true });
    expect(readScreenShareSettings({ getItem: () => "{" })).toEqual(defaultScreenShareSettings());
  });

  test("round-trip through storage", () => {
    const items = new Map<string, string>();
    const storage = { getItem: (key: string) => items.get(key) ?? null, setItem: (key: string, value: string) => { items.set(key, value); } };
    const settings = { codec: "vp8" as const, hidePreviewInBackground: false };
    expect(saveScreenShareSettings(settings, storage)).toBe(true);
    expect(readScreenShareSettings(storage)).toEqual(settings);
  });

  test("ignore unknown codecs and only accept false to show the background preview", () => {
    expect(readScreenShareSettings(storageWith({ codec: "av1", hidePreviewInBackground: "no" })))
      .toEqual({ codec: "h264", hidePreviewInBackground: true });
  });

  test("pick the preferred codec the browser can send, else the other one", () => {
    const vp8 = { kind: "video" as const, mimeType: "video/VP8", clockRate: 90000 };
    const h264 = { kind: "video" as const, mimeType: "video/H264", clockRate: 90000 };
    const rtx = { kind: "video" as const, mimeType: "video/rtx", clockRate: 90000 };
    expect(preferredVideoCodec([vp8, rtx, h264], "h264")).toBe(h264);
    expect(preferredVideoCodec([vp8, rtx, h264], "vp8")).toBe(vp8);
    expect(preferredVideoCodec([vp8, rtx], "h264")).toBe(vp8);
    expect(preferredVideoCodec([h264], "vp8")).toBe(h264);
    expect(preferredVideoCodec(undefined, "h264")).toBeUndefined();
  });
});
