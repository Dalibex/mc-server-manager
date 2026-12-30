import { createI18n } from "vue-i18n";
import en from "./locales/en.json";
import es from "./locales/es.json";

export function pickLocale(language: string): "es" | "en" {
  return language.toLowerCase().startsWith("es") ? "es" : "en";
}

const dates = { long: { dateStyle: "medium", timeStyle: "short" } } as const;

export const i18n = createI18n({
  legacy: false,
  locale: pickLocale(navigator.language),
  fallbackLocale: "en",
  messages: { en, es },
  datetimeFormats: { en: dates, es: dates },
});
