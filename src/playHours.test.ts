import { afterEach, expect, test, vi } from "vitest";
import type { PlayHour } from "./api";
import { momentOf, playedText, stepOf, summaryOf, topOf, weekOf, type Week } from "./playHours";

afterEach(() => vi.unstubAllEnvs());
const liveIn = (zone: string) => vi.stubEnv("TZ", zone);

/** An hour of the core, by its time in UTC. */
const measured = (time: string, playerMinutes: number, minutes = 60): PlayHour => ({
  hour: Date.parse(`${time}:00Z`) / 3_600_000,
  minutes,
  playerMinutes,
});

/** The hours of the table with some data, such as `6 21: 1.5`. Monday is day 0. */
const cells = (week: Week) =>
  week.flatMap((day, index) =>
    day.flatMap((cell, hour) => (cell === null ? [] : [`${index} ${hour}: ${cell.average}`])),
  );

/** Every hour from a moment, with the players that a function gives for the local time. */
function hoursFrom(start: string, count: number, players: (date: Date) => number) {
  const first = Date.parse(start) / 3_600_000;
  return Array.from({ length: count }, (_, index) => {
    const hour = first + index;
    return { hour, minutes: 60, playerMinutes: 60 * players(new Date(hour * 3_600_000)) };
  });
}

test("puts each hour in the time of the computer", () => {
  const sunday = [measured("2026-12-27T23:00", 90)];
  liveIn("UTC");
  expect(cells(weekOf(sunday))).toEqual(["6 23: 1.5"]);
  liveIn("Europe/Madrid");
  expect(cells(weekOf(sunday))).toEqual(["0 0: 1.5"]);
  liveIn("America/New_York");
  expect(cells(weekOf(sunday))).toEqual(["6 18: 1.5"]);
});

test("joins the same hour of several weeks, and tells apart nobody and no data", () => {
  liveIn("UTC");
  const week = weekOf([
    measured("2026-12-05T21:00", 120),
    measured("2026-12-12T21:00", 0, 20),
    measured("2026-12-19T22:00", 0),
  ]);
  expect(cells(week)).toEqual(["5 21: 1.5", "5 22: 0"]);
});

test("in a place with half hours, an hour is in two", () => {
  liveIn("Asia/Kolkata");
  const week = weekOf([measured("2026-12-28T10:00", 60), measured("2026-12-28T11:00", 180)]);
  // From 15:30 to 17:30
  expect(cells(week)).toEqual(["0 15: 1", "0 16: 2", "0 17: 3"]);
  liveIn("Asia/Kathmandu");
  expect(cells(weekOf([measured("2026-12-28T18:00", 60)]))).toEqual(["0 23: 1", "1 0: 1"]);
});

test("the day of the change of the hour has the right hours", () => {
  liveIn("Europe/Madrid");
  // At 3:00 it was 2:00 again, so two hours have the same name
  const autumn = ["2026-10-24T23:00", "2026-10-25T00:00", "2026-10-25T01:00", "2026-10-25T02:00"];
  expect(cells(weekOf(autumn.map((time, index) => measured(time, 60 * index))))).toEqual([
    "6 1: 0",
    "6 2: 1.5",
    "6 3: 3",
  ]);
  // After 1:59 came 3:00
  const spring = [measured("2026-03-29T00:00", 60), measured("2026-03-29T01:00", 120)];
  expect(cells(weekOf(spring))).toEqual(["6 1: 1", "6 3: 2"]);
});

const cell = (average: number, minutes = 60) => ({ average, minutes, playedDates: new Set<string>() });

test("the colors go from nobody to the busiest hour", () => {
  expect(topOf([[null, cell(0), cell(4)]])).toBe(4);
  expect([0, 0.01, 1, 1.01, 3, 3.01, 4].map((average) => stepOf(cell(average), 4))).toEqual([
    0, 1, 1, 2, 3, 4, 4,
  ]);
  // One visit of five minutes does not make a server look full
  expect(stepOf(cell(0.08), topOf([[cell(0.08)]]))).toBe(1);
  // Less than half an hour of data never has the strongest color
  expect(topOf([[cell(10, 29), cell(2, 30)]])).toBe(2);
  expect(stepOf(cell(10, 29), 2)).toBe(3);
});

/** Four weeks from a Tuesday. */
const month = (players: (date: Date) => number | null) =>
  hoursFrom("2026-12-01T00:00Z", 28 * 24, (date) => players(date) ?? 0).filter(
    ({ hour }) => players(new Date(hour * 3_600_000)) !== null,
  );

test("waits for three days of data before it says something", () => {
  liveIn("UTC");
  expect(summaryOf([])).toEqual({ kind: "early", hours: 0 });
  expect(summaryOf([measured("2026-12-28T10:00", 0, 59)])).toEqual({ kind: "early", hours: 0 });
  const days = hoursFrom("2026-12-28T00:00Z", 72, () => 0);
  expect(summaryOf(days.slice(0, 48))).toEqual({ kind: "early", hours: 48 });
  expect(summaryOf(days)).toEqual({ kind: "nobody" });
  // Some minutes are not a day, and three evenings are not enough
  const third = measured("2026-12-30T10:00", 0, 29);
  expect(summaryOf([...days.slice(0, 48), third])).toEqual({ kind: "early", hours: 48 });
  const evenings = days.filter((_, index) => index % 24 >= 20);
  expect(summaryOf(evenings)).toEqual({ kind: "early", hours: 12 });
});

test("says when people play", () => {
  liveIn("Europe/Madrid");
  const evenings = month((date) => {
    if (date.getDay() === 6 && date.getHours() === 21) return 5;
    return date.getHours() >= 19 && date.getHours() < 23 ? 1 : 0;
  });
  // In the week there are 7 + 7 + 11 + 7 players in those hours, and three of them have most
  expect(summaryOf(evenings)).toEqual({
    kind: "played",
    range: { from: 19, to: 22 },
    best: { day: 5, hour: 21 },
    hasGaps: false,
  });
  // Around midnight
  const nights = month((date) => ([23, 0, 1].includes(date.getHours()) ? 2 : 0));
  expect(summaryOf(nights)).toMatchObject({ range: { from: 23, to: 2 }, best: null });
});

/** The app is open from 16:00 to 23:00, and also in the morning of some days. */
const withMornings = (days: readonly number[]) =>
  month((date) => {
    const hour = date.getHours();
    if (days.includes(date.getDay()) && hour >= 9 && hour < 13) return hour < 11 ? 3 : 0;
    if (hour < 16 || hour === 23) return null;
    return hour >= 19 && hour < 21 ? 1 : 0;
  });

test("an hour that the app measured on fewer days does not lose players for it", () => {
  liveIn("UTC");
  // Those hours have 3, 3, 1 and 1 players when somebody measures them
  expect(summaryOf(withMornings([1, 2, 3, 4]))).toEqual({
    kind: "played",
    range: { from: 9, to: 11 },
    best: null,
    hasGaps: true,
  });
});

test("an hour of less than four days of the week is not one of every day", () => {
  liveIn("UTC");
  // Four Mondays with three players in the morning, and four weeks of evenings
  for (const days of [[1], [0, 6], [1, 2, 3]]) {
    expect(summaryOf(withMornings(days))).toMatchObject({
      range: { from: 19, to: 21 },
      hasGaps: true,
    });
  }
});

test("a minute with ten players is not the best hour", () => {
  liveIn("UTC");
  const hours = month((date) => {
    if (date.getHours() === 4) return null;
    return date.getHours() === 20 ? 2 : 0;
  });
  hours.push(measured("2026-12-23T04:00", 10, 1));
  expect(topOf(weekOf(hours))).toBe(2);
  expect(summaryOf(hours)).toEqual({
    kind: "played",
    range: { from: 20, to: 21 },
    best: null,
    hasGaps: true,
  });
});

test("one Saturday is not every Saturday", () => {
  liveIn("UTC");
  const party = (day: number, hour: number) => day === 12 && hour >= 20 && hour < 22;
  const week = hoursFrom("2026-12-10T00:00Z", 7 * 24, (date) =>
    party(date.getDate(), date.getHours()) ? 5 : 0,
  );
  const nothing = { kind: "played", range: null, best: null, hasGaps: false };
  expect(summaryOf(week)).toEqual(nothing);
  // The next one, only the first hour has clearly more
  const another = hoursFrom("2026-12-17T00:00Z", 7 * 24, (date) => {
    if (date.getDate() !== 19) return 0;
    return { 20: 5, 21: 1 }[date.getHours()] ?? 0;
  });
  expect(summaryOf([...week, ...another])).toEqual({
    ...nothing,
    range: { from: 20, to: 22 },
    best: { day: 5, hour: 20 },
  });
});

test("two players who never leave do not make a best hour", () => {
  liveIn("UTC");
  const nothing = { kind: "played", range: null, best: null };
  expect(summaryOf(month(() => 2))).toEqual({ ...nothing, hasGaps: false });
  // The app was only open in those hours, and it does not know the other ones
  const afternoons = month((date) => (date.getHours() >= 15 && date.getHours() < 23 ? 2 : null));
  expect(summaryOf(afternoons)).toEqual({ ...nothing, hasGaps: true });
});

test("does not say anything about the hours in the middle without data", () => {
  liveIn("UTC");
  const hours = month((date) => {
    if (date.getHours() === 21) return null;
    return [20, 22].includes(date.getHours()) ? 2 : 0;
  });
  expect(summaryOf(hours)).toMatchObject({ kind: "played", range: null, hasGaps: true });
});

test("an hour with almost as many players as another is not the best one", () => {
  liveIn("UTC");
  const hours = month((date) => (date.getDay() === 6 ? ({ 20: 3, 21: 3.2 }[date.getHours()] ?? 0) : 0));
  expect(summaryOf(hours)).toMatchObject({ range: { from: 20, to: 22 }, best: null });
});

test("a day and an hour have a name", () => {
  liveIn("Europe/Madrid");
  const saturday = momentOf({ day: 5, hour: 21 });
  expect([saturday.getDay(), saturday.getHours()]).toEqual([6, 21]);
});

test("writes how long somebody has played", () => {
  const text = (seconds: number) => playedText(seconds, (hours) => hours.toLocaleString("en"));
  expect([0, 59, 60, 3599, 3600, 12_000, 35_999, 36_000, 4_446_000].map(text)).toEqual([
    "< 1 min",
    "< 1 min",
    "1 min",
    "59 min",
    "1 h",
    "3 h 20 min",
    "9 h 59 min",
    "10 h",
    "1,235 h",
  ]);
});
