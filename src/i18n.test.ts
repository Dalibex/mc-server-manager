import { expect, test } from "vitest";
import { pickLocale } from "./i18n";
import en from "./locales/en.json";
import es from "./locales/es.json";

function keys(value: object, prefix = ""): string[] {
  return Object.entries(value).flatMap(([key, item]) =>
    typeof item === "object" ? keys(item, `${prefix}${key}.`) : [prefix + key],
  );
}

test("both languages have the same texts", () => {
  expect(keys(es).sort()).toEqual(keys(en).sort());
});

test("Spanish variants use Spanish and any other language uses English", () => {
  expect(pickLocale("es-MX")).toBe("es");
  expect(pickLocale("fr-FR")).toBe("en");
});
