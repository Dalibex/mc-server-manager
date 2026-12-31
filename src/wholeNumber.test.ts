import { expect, test } from "vitest";
import { parseWhole } from "./wholeNumber";

test("takes only a whole number between the limits", () => {
  const minutes = (text: string) => parseWhole(text, 5, 1440);
  expect([" 45 ", "5", "1440", "0045"].map(minutes)).toEqual([45, 5, 1440, 45]);
  const wrong = ["", " ", "4", "1441", "0", "-45", "4.5", "4,5", "1e3", "0x20", "45 min", "Infinity"];
  expect(wrong.map(minutes)).toEqual(wrong.map(() => null));
});
