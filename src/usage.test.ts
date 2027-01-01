import { expect, test } from "vitest";
import {
  durationText,
  lastOf,
  minutesOf,
  piecesOf,
  place,
  pointsOf,
  rangeText,
  stayText,
  topOf,
} from "./usage";

test("skips the points without a measure", () => {
  const points = [
    { time: 1, memoryMb: 5, cpuPermille: null },
    { time: 2, memoryMb: null, cpuPermille: 125 },
  ];
  expect(pointsOf(points, "cpu")).toEqual([{ time: 2, value: 12.5 }]);
  expect(pointsOf(points, "memory")).toEqual([{ time: 1, value: 5 }]);
});

test("puts now at the right and never leaves the box", () => {
  const scale = { end: 120, minutes: 2, max: 50 };
  expect(place({ time: 120, value: 25 }, scale)).toEqual({ x: 100, y: 50 });
  expect(place({ time: 0, value: 80 }, scale)).toEqual({ x: 0, y: 0 });
});

test("shows more minutes as the points arrive, up to the range", () => {
  const minutes = (range: 10 | 60 | 1440) =>
    [undefined, 990, 900, 400, -50_000, -90_000].map((first) => minutesOf(first, 1000, range));
  expect(minutes(10)).toEqual([1, 1, 2, 10, 10, 10]);
  expect(minutes(60)).toEqual([1, 1, 2, 10, 60, 60]);
  expect(minutes(1440)).toEqual([1, 1, 2, 10, 1440, 1440]);
});

test("breaks the line while nobody was measuring", () => {
  const pieces = (times: number[], step: number) =>
    piecesOf(
      times.map((time) => ({ time, value: 1 })),
      step,
    ).map((piece) => piece.map(({ time }) => time));
  expect(pieces([0, 5, 65, 200], 60)).toEqual([[0, 5, 65, 200]]);
  expect(pieces([0, 5, 65, 300], 60)).toEqual([[0, 5, 65], [300]]);
  expect(pieces([0, 300, 1500], 300)).toEqual([[0, 300], [1500]]);
  expect(pieces([], 60)).toEqual([]);
});

test("an old point is not the value of now", () => {
  const points = [{ time: 100, value: 7 }];
  expect(lastOf(points, 180, 60)?.value).toBe(7);
  expect(lastOf(points, 500, 60)).toBeNull();
  expect(lastOf(points, 500, 300)?.value).toBe(7);
  expect(lastOf([], 0, 60)).toBeNull();
});

test("fits the chart to a small percentage", () => {
  const top = (value: number) => topOf([{ time: 0, value }]);
  expect([top(3), top(9.5), top(40), top(60), topOf([])]).toEqual([10, 25, 50, 100, 10]);
});

test("writes a time with seconds", () => {
  expect(durationText(-5)).toBe("0 s");
  expect(durationText(59_900)).toBe("59 s");
  expect(durationText(65_000)).toBe("1 min 05 s");
  expect(durationText(2 * 3_600_000 + 9000)).toBe("2 h 00 min 09 s");
  expect(durationText(27 * 3_600_000)).toBe("1 d 03 h 00 min 00 s");
  const day = 24 * 3_600_000;
  const years = (amount: number) => `${amount} years`;
  expect(durationText(364 * day, years)).toBe("364 d 00 h 00 min 00 s");
  expect(durationText((2 * 365 + 3) * day + 5000, years)).toBe("2 years 3 d 00 h 00 min 05 s");
  expect(durationText(365 * day, years)).toBe("1 years 0 s");
  expect([rangeText(10), rangeText(60), rangeText(1440)]).toEqual(["10 min", "1 h", "24 h"]);
});

test("writes how long a player has been in", () => {
  const minute = 60_000;
  const stay = (minutes: number) => stayText(minutes * minute);
  expect([stay(-1), stay(0.9), stay(1), stay(59)]).toEqual([null, null, "1 min", "59 min"]);
  expect([stay(125), stay(120)]).toEqual(["2 h 5 min", "2 h"]);
  expect([stay(27 * 60 + 9), stay(24 * 60 + 5)]).toEqual(["1 d 3 h", "1 d"]);
  // Nobody knows the rest, so the minutes would say too much
  const rough = (minutes: number) => stayText(minutes * minute, true);
  expect([rough(0), rough(45), rough(125), rough(27 * 60)]).toEqual([null, "45 min", "2 h", "1 d"]);
});
