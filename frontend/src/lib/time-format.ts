import { derived, writable } from "svelte/store";

/** How clock times are shown: the locale's own convention, or a fixed 12- or 24-hour clock. */
export type TimeFormat = "system" | "12h" | "24h";

const storageKey = "korero:time-format";

function isTimeFormat(value: unknown): value is TimeFormat {
  return value === "system" || value === "12h" || value === "24h";
}

function readTimeFormat(): TimeFormat {
  try {
    const saved = localStorage.getItem(storageKey);
    return isTimeFormat(saved) ? saved : "system";
  } catch {
    return "system";
  }
}

export const timeFormat = writable<TimeFormat>(readTimeFormat());

/** Applies the choice now; returns false when it could not be saved for later sessions. */
export function setTimeFormat(value: TimeFormat): boolean {
  timeFormat.set(value);
  try {
    if (value === "system") localStorage.removeItem(storageKey);
    else localStorage.setItem(storageKey, value);
    return true;
  } catch {
    return false;
  }
}

/** `Intl.DateTimeFormat` options that force the chosen clock; empty when following the locale. */
export function hourCycleOptions(format: TimeFormat): Intl.DateTimeFormatOptions {
  // hourCycle avoids the "24:05" midnight some engines produce for `hour12: false`.
  if (format === "12h") return { hourCycle: "h12" };
  if (format === "24h") return { hourCycle: "h23" };
  return {};
}

/** Reactive `Intl` options for the chosen clock, to spread into `toLocaleString` and `DateTimeFormat` calls. */
export const timeOptions = derived(timeFormat, hourCycleOptions);

/** Short time of day shown beside chat messages. */
export const messageTime = derived(timeFormat, (format) => new Intl.DateTimeFormat(undefined, {
  hour: "numeric",
  minute: "2-digit",
  ...hourCycleOptions(format),
}));

const dayjsTimes = {
  "12h": { LT: "h:mm A", LTS: "h:mm:ss A" },
  "24h": { LT: "HH:mm", LTS: "HH:mm:ss" },
} as const;

/** Rewrites dayjs localized time tokens (`LT`, `LTS`, `LLL`) to the chosen clock. */
export function dayjsTimeFormat(template: string, format: TimeFormat) {
  if (format === "system") return template;
  const times = dayjsTimes[format];
  return template.replace(/LLL|LTS|LT/g, (token) => token === "LLL" ? `LL ${times.LT}` : times[token as "LT" | "LTS"]);
}
