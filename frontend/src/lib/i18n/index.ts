import dayjs from "dayjs";
import i18next, { type TOptions } from "i18next";
import { get, writable } from "svelte/store";

type Translations = Record<string, unknown>;
type Locale = { name: string; load: () => Promise<{ default: Translations }>; dayjs?: () => Promise<{ default: ILocale }> };
type ILocale = Parameters<typeof dayjs.locale>[0];

export const defaultLocale = "en";

/** Add a language by registering its JSON file (and optionally its dayjs locale) here. */
export const locales = {
  en: { name: "English", load: () => import("./locales/en.json") },
} satisfies Record<string, Locale>;

export type LocaleCode = keyof typeof locales;
export type LocalePreference = "system" | LocaleCode;

const storageKey = "korero-locale";
const browser = typeof window !== "undefined";

function isLocale(value: unknown): value is LocaleCode {
  return typeof value === "string" && Object.hasOwn(locales, value);
}

export function systemLocale(): LocaleCode {
  if (!browser) return defaultLocale;
  for (const language of navigator.languages) {
    if (isLocale(language)) return language;
    // Fall back from a regional code such as "en-NZ" to its base language.
    const base = language.split("-")[0];
    if (isLocale(base)) return base;
  }
  return defaultLocale;
}

function readPreference(): LocalePreference {
  if (!browser) return "system";
  try {
    const saved = localStorage.getItem(storageKey);
    return isLocale(saved) ? saved : "system";
  } catch {
    return "system";
  }
}

export const localePreference = writable<LocalePreference>(readPreference());
export const locale = writable<LocaleCode>(defaultLocale);
/** Reactive translator: use `$_("key")` in components so text updates when the language changes. */
export const _ = writable((key: string, options?: TOptions) => i18next.t(key, options ?? {}));

/** Non-reactive translator for code that runs outside components, such as error messages. */
export function t(key: string, options?: TOptions): string {
  return get(_)(key, options);
}

async function resources(code: LocaleCode) {
  if (!i18next.hasResourceBundle(code, "translation")) {
    const { default: translations } = await locales[code].load();
    i18next.addResourceBundle(code, "translation", translations);
  }
}

async function applyLocale(code: LocaleCode) {
  await resources(code);
  if (code !== defaultLocale) await resources(defaultLocale);
  await i18next.changeLanguage(code);
  const dayjsLocale: Locale["dayjs"] = (locales[code] as Locale).dayjs;
  if (dayjsLocale) {
    try {
      dayjs.locale((await dayjsLocale()).default);
    } catch {
      dayjs.locale("en");
    }
  } else dayjs.locale("en");
  if (browser) document.documentElement.lang = code;
  locale.set(code);
  _.set((key, options) => i18next.t(key, options ?? {}));
}

let started: Promise<void> | undefined;

export function initI18n(): Promise<void> {
  started ??= (async () => {
    await i18next.init({
      lng: defaultLocale,
      fallbackLng: defaultLocale,
      // Svelte escapes text it renders, so i18next must not escape it again.
      interpolation: { escapeValue: false },
      resources: {},
    });
    const preference = get(localePreference);
    await applyLocale(preference === "system" ? systemLocale() : preference);
    if (browser) {
      window.addEventListener("languagechange", () => {
        if (get(localePreference) === "system") void applyLocale(systemLocale());
      });
    }
  })();
  return started;
}

export async function setLocalePreference(preference: LocalePreference) {
  localePreference.set(preference);
  try {
    if (preference === "system") localStorage.removeItem(storageKey);
    else localStorage.setItem(storageKey, preference);
  } catch {
    // The choice still applies for this session.
  }
  await applyLocale(preference === "system" ? systemLocale() : preference);
}
