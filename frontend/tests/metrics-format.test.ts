import { expect, test } from "bun:test";
import { formatBitrate, formatBytes, usageLevel } from "../src/lib/metrics-format";

test("formats byte counts in binary units", () => {
  expect(formatBytes(0)).toBe("0 B");
  expect(formatBytes(1023)).toBe("1023 B");
  expect(formatBytes(1536)).toBe("1.5 KiB");
  expect(formatBytes(536870912)).toBe("512 MiB");
  expect(formatBytes(2147483648)).toBe("2 GiB");
});

test("formats bitrates in decimal units", () => {
  expect(formatBitrate(0)).toBe("0 bps");
  expect(formatBitrate(64000)).toBe("64 kbps");
  expect(formatBitrate(1250000)).toBe("1.3 Mbps");
  expect(formatBitrate(250000000)).toBe("250 Mbps");
});

test("classifies usage against a budget", () => {
  expect(usageLevel(10, 100)).toBe("normal");
  expect(usageLevel(80, 100)).toBe("warning");
  expect(usageLevel(95, 100)).toBe("critical");
  expect(usageLevel(150, 100)).toBe("critical");
  expect(usageLevel(0, 0)).toBe("normal");
});
