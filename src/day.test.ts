import { expect, test } from "vitest";
import { dayOf } from "./day";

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
