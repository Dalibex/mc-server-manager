import en from "./locales/en.json";
import es from "./locales/es.json";

/** Every language of the app. `CONTRIBUTING.md` says how to add one. Each has its own name, so that
 * somebody can find the way back, and `game` is its code in Minecraft, for the names of the items. */
export const LANGUAGES = {
  es: { name: "Español", game: "es_es", texts: es },
  en: { name: "English", game: "en_us", texts: en },
} satisfies Record<string, { name: string; game: string; texts: typeof en }>;
export type Language = keyof typeof LANGUAGES;

export function isLanguage(code: string | undefined): code is Language {
  return Object.keys(LANGUAGES).some((known) => known === code);
}

/** The language of the app for one of the system, such as `es-MX`: the same one, any variant of it,
 * or English. */
export function pickLanguage(system: string): Language {
  const [wanted, [base]] = [system.toLowerCase(), system.toLowerCase().split("-")];
  const codes = Object.keys(LANGUAGES).filter(isLanguage);
  return (
    codes.find((code) => code.toLowerCase() === wanted) ??
    codes.find((code) => code.toLowerCase().split("-")[0] === base) ??
    "en"
  );
}
