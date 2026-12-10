import type { RouteId } from "$app/types";

type SettingsRoute = Extract<RouteId, `/settings${string}`>;

/**
 * The settings page last shown during this app session. Kept in memory only, so a fresh
 * launch opens General again rather than wherever the previous session left off.
 */
let lastSettingsRoute = $state<SettingsRoute>("/settings/general");

export function settingsEntryRoute(): SettingsRoute {
  return lastSettingsRoute;
}

export function rememberSettingsRoute(route: string | null): void {
  if (route === "/settings" || route?.startsWith("/settings/")) lastSettingsRoute = route as SettingsRoute;
}
