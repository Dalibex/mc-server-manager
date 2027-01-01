import { expect, test } from "vitest";
import { agoText, dayOf, isThisWeek } from "./day";

test("a day begins at midnight, not 24 hours ago", () => {
  const now = new Date(2026, 11, 31, 0, 30).getTime();
  expect(dayOf(new Date(2026, 11, 31, 0, 0).getTime(), now)).toBe("today");
  expect(dayOf(new Date(2026, 11, 30, 23, 59).getTime(), now)).toBe("yesterday");
  expect(dayOf(new Date(2026, 11, 30, 0, 0).getTime(), now)).toBe("yesterday");
  expect(dayOf(new Date(2026, 11, 29, 23, 59).getTime(), now)).toBe("earlier");
});

test("the day before the first one of a month is yesterday", () => {
  const now = new Date(2027, 0, 1, 12).getTime();
  expect(dayOf(new Date(2026, 11, 31, 9).getTime(), now)).toBe("yesterday");
  // The clock of the server can be ahead
  expect(dayOf(now + 60_000, now)).toBe("today");
});

test("the name of a day is enough for six days", () => {
  const thursday = new Date(2026, 11, 31, 18).getTime();
  expect(isThisWeek(new Date(2026, 11, 25, 0, 0).getTime(), thursday)).toBe(true);
  expect(isThisWeek(new Date(2026, 11, 24, 23, 59).getTime(), thursday)).toBe(false);
});

test("says how long ago something was, without seconds", () => {
  const ago = (minutes: number, locale = "es") => agoText(0, minutes * 60_000, locale);
  expect(ago(48.9)).toBe("hace 48 minutos");
  expect(ago(48, "en")).toBe("48 minutes ago");
  expect([ago(1), ago(59), ago(60), ago(23 * 60 + 59), ago(24 * 60)]).toEqual([
    "hace 1 minuto",
    "hace 59 minutos",
    "hace 1 hora",
    "hace 23 horas",
    "hace 1 día",
  ]);
  // A moment ago, or with a clock that has changed
  expect([ago(0), ago(-9)]).toEqual(["hace 1 minuto", "hace 1 minuto"]);
});
