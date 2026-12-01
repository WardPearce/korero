import { expect, test } from "bun:test";
import { memoClock, outsideHold, playFailure, releaseOutcome, voiceMemoFormat, voiceMemoLimitMs, voiceMemoName } from "../src/lib/media/voice-memo";

test("memo format prefers opus in webm, then ogg, then mp4", () => {
  expect(voiceMemoFormat(() => true)).toEqual({ mimeType: "audio/webm;codecs=opus", extension: "weba" });
  expect(voiceMemoFormat((type) => type.startsWith("audio/ogg"))?.extension).toBe("ogg");
  expect(voiceMemoFormat((type) => type === "audio/mp4")?.extension).toBe("m4a");
  expect(voiceMemoFormat(() => false)).toBeUndefined();
});

test("memo names carry the time and an audio extension", () => {
  expect(voiceMemoName({ mimeType: "audio/mp4", extension: "m4a" }, new Date(2026, 11, 2, 9, 5, 7)))
    .toBe("voice-memo-2026-12-02-090507.m4a");
});

test("memo length is capped by time and by the attachment limit", () => {
  expect(voiceMemoLimitMs(32 * 1048576)).toBe(300000);
  expect(voiceMemoLimitMs(1048576)).toBe(Math.floor(1048576 * 8 * 0.9 / 32000 * 1000));
});

test("a short press is a tap, and cancelling wins over sending", () => {
  expect(releaseOutcome(399, false)).toBe("tooShort");
  expect(releaseOutcome(400, false)).toBe("send");
  expect(releaseOutcome(5000, true)).toBe("cancel");
  expect(releaseOutcome(100, true)).toBe("cancel");
});

test("memo times read as minutes and seconds", () => {
  expect(memoClock(0)).toBe("0:00");
  expect(memoClock(65.9)).toBe("1:05");
  expect(memoClock(300)).toBe("5:00");
  expect(memoClock(Number.POSITIVE_INFINITY)).toBe("0:00");
  expect(memoClock(Number.NaN)).toBe("0:00");
});

test("a pointer beyond the button's slack has slid away", () => {
  const button = { left: 100, right: 140, top: 200, bottom: 240 };
  expect(outsideHold(button, 120, 220)).toBe(false);
  expect(outsideHold(button, 76, 220)).toBe(false);
  expect(outsideHold(button, 75, 220)).toBe(true);
  expect(outsideHold(button, 120, 265)).toBe(true);
});

test("a play blocked for want of a gesture is retried, not reported as broken", () => {
  expect(playFailure(new DOMException("needs a gesture", "NotAllowedError"))).toBe("blocked");
  expect(playFailure(new DOMException("bad file", "NotSupportedError"))).toBe("failed");
  expect(playFailure(new Error("other"))).toBe("failed");
});
