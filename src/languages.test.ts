import { expect, test } from "vitest";
import { isLanguage, LANGUAGES, pickLanguage } from "./languages";

const texts = (value: object, prefix = ""): [key: string, text: string][] =>
  Object.entries(value).flatMap(([key, item]) =>
    typeof item === "object" ? texts(item, `${prefix}${key}.`) : [[prefix + key, String(item)]],
  );
const english = new Map(texts(LANGUAGES.en.texts));
/** The values that a text takes, such as `{name}`. A plural can repeat them. */
const values = (text = "") => [...new Set(text.match(/\{\w+\}/g))].sort();

test.each(Object.entries(LANGUAGES))("%s has every text, with the same values", (_, language) => {
  const own = texts(language.texts);
  expect(own.map(([key]) => key).sort()).toEqual([...english.keys()].sort());
  const wrong = own.filter(([key, text]) => `${values(text)}` !== `${values(english.get(key))}`);
  expect(wrong).toEqual([]);
});

test("a variant uses its language, and one that the app does not have uses English", () => {
  expect(["es", "es-MX", "ES-es", "en-GB", "fr-FR", ""].map(pickLanguage)).toEqual([
    "es",
    "es",
    "es",
    "en",
    "en",
    "en",
  ]);
  expect(["es", "xx", "toString", undefined].map(isLanguage)).toEqual([true, false, false, false]);
});
