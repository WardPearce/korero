function scaled(value: number, base: number, units: readonly string[]) {
  let index = 0;
  while (Math.abs(value) >= base && index < units.length - 1) {
    value /= base;
    index++;
  }
  const digits = index === 0 || value >= 100 ? 0 : 1;
  return `${Number(value.toFixed(digits))} ${units[index]}`;
}

export const formatBytes = (bytes: number) => scaled(bytes, 1024, ["B", "KiB", "MiB", "GiB", "TiB"]);
export const formatBitrate = (bitsPerSecond: number) => scaled(bitsPerSecond, 1000, ["bps", "kbps", "Mbps", "Gbps"]);

export type UsageLevel = "normal" | "warning" | "critical";
/** Warn at 80% of a budget and flag it as critical at 95%. */
export function usageLevel(used: number, limit: number): UsageLevel {
  if (limit <= 0) return "normal";
  const share = used / limit;
  return share >= 0.95 ? "critical" : share >= 0.8 ? "warning" : "normal";
}
