import { createI18n } from "vue-i18n";
import { LANGUAGES, pickLanguage, type Language } from "./languages";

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

/** The same for every language. */
function forEach<Value>(valueOf: (language: Language) => Value) {
  const codes = Object.keys(LANGUAGES) as Language[];
  return Object.fromEntries(codes.map((code) => [code, valueOf(code)])) as Record<Language, Value>;
}

export const i18n = createI18n({
  legacy: false,
  locale: pickLanguage(navigator.language),
  fallbackLocale: "en",
  messages: forEach((language) => LANGUAGES[language].texts),
  datetimeFormats: forEach(() => dates),
  numberFormats: forEach(() => numbers),
});
