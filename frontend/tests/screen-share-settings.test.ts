import { Capacitor } from "@capacitor/core";
import { describe, expect, spyOn, test } from "bun:test";
import { supportsBrowserScreenCapture } from "../src/lib/connection/platform";
import { browserVideoCodec } from "../src/lib/media/screen-codec";
import { defaultScreenShareSettings, readScreenShareSettings, saveScreenShareSettings } from "../src/lib/media/screen-share-settings";

const storageWith = (value: unknown) => ({ getItem: () => (value === undefined ? null : JSON.stringify(value)) });

describe("screen share settings", () => {
  test("hide the background preview by default", () => {
    expect(readScreenShareSettings(storageWith(undefined))).toEqual({ hidePreviewInBackground: true });
    expect(readScreenShareSettings({ getItem: () => "{" })).toEqual(defaultScreenShareSettings());
  });

  test("round-trip through storage", () => {
    const items = new Map<string, string>();
    const storage = { getItem: (key: string) => items.get(key) ?? null, setItem: (key: string, value: string) => { items.set(key, value); } };
    const settings = { hidePreviewInBackground: false };
    expect(saveScreenShareSettings(settings, storage)).toBe(true);
    expect(readScreenShareSettings(storage)).toEqual(settings);
  });

  test("keep the preview preference from settings that also stored a codec", () => {
    expect(readScreenShareSettings(storageWith({ codec: "h264", hidePreviewInBackground: false })))
      .toEqual({ hidePreviewInBackground: false });
    expect(readScreenShareSettings(storageWith({ codec: "vp8", hidePreviewInBackground: "no" })))
      .toEqual({ hidePreviewInBackground: true });
  });
});

describe("browser video codec", () => {
  test("prefer negotiated VP8 and fall back to H.264", () => {
    const vp8 = { kind: "video" as const, mimeType: "video/VP8", clockRate: 90000 };
    const h264 = { kind: "video" as const, mimeType: "video/H264", clockRate: 90000 };
    const rtx = { kind: "video" as const, mimeType: "video/rtx", clockRate: 90000 };
    expect(browserVideoCodec([h264, rtx, vp8])).toBe(vp8);
    expect(browserVideoCodec([h264, rtx])).toBe(h264);
    expect(browserVideoCodec([rtx])).toBeUndefined();
    expect(browserVideoCodec(undefined)).toBeUndefined();
  });
});

test("browser screen capture stays disabled in Android and Tauri even if the webview exposes a picker", () => {
  const keys = ["navigator", "window", "isTauri"] as const;
  const original = keys.map((key) => [key, Object.getOwnPropertyDescriptor(globalThis, key)] as const);
  const platform = spyOn(Capacitor, "getPlatform");

  try {
    Object.defineProperties(globalThis, {
      navigator: { configurable: true, value: { mediaDevices: { getDisplayMedia() {} } } },
      window: { configurable: true, value: { __KORERO_PLATFORM__: "linux" } },
      isTauri: { configurable: true, writable: true, value: false },
    });
    platform.mockReturnValue("web");
    expect(supportsBrowserScreenCapture()).toBe(true);
    platform.mockReturnValue("android");
    expect(supportsBrowserScreenCapture()).toBe(false);
    platform.mockReturnValue("web");
    Reflect.set(globalThis, "isTauri", true);
    expect(supportsBrowserScreenCapture()).toBe(false);
  } finally {
    platform.mockRestore();
    for (const [key, descriptor] of original) {
      if (descriptor) Object.defineProperty(globalThis, key, descriptor);
      else Reflect.deleteProperty(globalThis, key);
    }
  }
});
