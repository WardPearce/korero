import { expect, test } from "bun:test";
import dayjs from "dayjs";
import localizedFormat from "dayjs/plugin/localizedFormat";
import { dayjsTimeFormat, hourCycleOptions } from "../src/lib/time-format";

dayjs.extend(localizedFormat);
const afternoon = new Date(2026, 0, 1, 14, 5, 9);

test("leaves localized tokens alone when following the system", () => {
  expect(dayjsTimeFormat("dddd, LLL", "system")).toBe("dddd, LLL");
  expect(hourCycleOptions("system")).toEqual({});
});

test("rewrites dayjs time tokens to the chosen clock", () => {
  expect(dayjsTimeFormat("LT", "24h")).toBe("HH:mm");
  expect(dayjsTimeFormat("dddd, LL LTS", "12h")).toBe("dddd, LL h:mm:ss A");
  expect(dayjsTimeFormat("dddd, LLL", "24h")).toBe("dddd, LL HH:mm");
  expect(dayjsTimeFormat("L", "24h")).toBe("L");
  expect(dayjs(afternoon).format(dayjsTimeFormat("LLL", "24h"))).toBe("January 1, 2026 14:05");
  expect(dayjs(afternoon).format(dayjsTimeFormat("LTS", "12h"))).toBe("2:05:09 PM");
});

test("forces the hour cycle in Intl formatting", () => {
  const format = (clock: "12h" | "24h") =>
    new Intl.DateTimeFormat("en-GB", { hour: "numeric", minute: "2-digit", ...hourCycleOptions(clock) }).format(afternoon);
  expect(format("24h")).toBe("14:05");
  expect(format("12h").toLowerCase().replace(/\s/g, " ")).toBe("2:05 pm");
  const midnight = new Intl.DateTimeFormat("en-US", { hour: "numeric", minute: "2-digit", ...hourCycleOptions("24h") });
  expect(midnight.format(new Date(2026, 0, 1, 0, 5))).toBe("00:05");
});
