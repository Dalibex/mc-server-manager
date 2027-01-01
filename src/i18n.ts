import { createI18n } from "vue-i18n";
import en from "./locales/en.json";
import es from "./locales/es.json";

export function pickLocale(language: string): "es" | "en" {
  return language.toLowerCase().startsWith("es") ? "es" : "en";
}

const dates = {
  long: { dateStyle: "medium", timeStyle: "short" },
  time: { timeStyle: "medium" },
  day: { dateStyle: "medium" },
  hour: { timeStyle: "short" },
  shortHour: { hour: "numeric" },
  weekday: { weekday: "long" },
  shortWeekday: { weekday: "short" },
} as const;
const numbers = { percent: { style: "percent", maximumFractionDigits: 1 } } as const;

export const i18n = createI18n({
  legacy: false,
  locale: pickLocale(navigator.language),
  fallbackLocale: "en",
  messages: { en, es },
  datetimeFormats: { en: dates, es: dates },
  numberFormats: { en: numbers, es: numbers },
});
