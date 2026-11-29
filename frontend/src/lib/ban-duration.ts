const hour = 60 * 60;
const day = 24 * hour;

/** Ban lengths offered to moderators; the server caps timed bans at one year. */
export const banDurations = {
  never: { label: "ban.duration.never", seconds: undefined },
  "1h": { label: "ban.duration.hour1", seconds: hour },
  "24h": { label: "ban.duration.hours24", seconds: day },
  "7d": { label: "ban.duration.days7", seconds: 7 * day },
  "30d": { label: "ban.duration.days30", seconds: 30 * day },
  "365d": { label: "ban.duration.year1", seconds: 365 * day },
} as const;

export type BanDuration = keyof typeof banDurations;

export const banDurationOptions = (Object.keys(banDurations) as BanDuration[])
  .map((value) => ({ value, label: banDurations[value].label }));

export function banPayload(accountId: string, duration: BanDuration) {
  const expiresInSeconds = banDurations[duration].seconds;
  return expiresInSeconds === undefined ? { accountId } : { accountId, expiresInSeconds };
}
