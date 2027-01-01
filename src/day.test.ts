import { expect, test } from "vitest";
import { dayOf, isThisWeek } from "./day";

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
