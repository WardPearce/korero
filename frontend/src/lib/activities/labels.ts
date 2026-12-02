import { t } from "#lib/i18n";

/** A translated label, falling back to the server's English text for games this client has no strings for. */
function translated(key: string, fallback: string) {
  const text = t(key);
  return text === key ? fallback : text;
}

export const gameName = (id: string, fallback = id) => translated(`activities.games.${id}.name`, fallback);
export const gameDescription = (id: string, fallback = "") => translated(`activities.games.${id}.description`, fallback);
export const resultReason = (reason: string) => translated(`activities.results.reason.${reason}`, reason);

const settingKeys: Record<string, string> = { minutes: "activities.settings.minutes", increment: "activities.settings.increment",
  colours: "activities.settings.colours", bestOf: "activities.settings.bestOf", matchLength: "activities.settings.matchLength",
  cube: "activities.settings.cube" };

/** The label for a lobby setting. */
export const settingLabel = (key: string) => settingKeys[key] ? t(settingKeys[key]) : key;

/** The label for one value of a lobby setting. */
export function settingValue(key: string, value: unknown) {
  switch (key) {
    case "minutes": return value === 0 ? t("activities.settings.noClock") : t("activities.settings.minutesValue", { count: Number(value) });
    case "increment": return t("activities.settings.incrementValue", { count: Number(value) });
    case "colours": return translated(`activities.settings.colour.${String(value)}`, String(value));
    case "bestOf": return t("activities.settings.bestOfValue", { count: Number(value) });
    case "matchLength": return t("activities.settings.matchPoints", { count: Number(value) });
    default: return String(value);
  }
}
