import { initI18n } from "#lib/i18n";

export const ssr = false;
export const prerender = false;

export async function load() {
  await initI18n();
}
