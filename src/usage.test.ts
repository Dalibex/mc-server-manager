import { expect, test } from "vitest";
import {
  addSample,
  durationText,
  HISTORY_MS,
  minutesOf,
  piecesOf,
  place,
  pointsOf,
  topOf,
} from "./usage";

const sample = (time: number, started = 1) => ({
  started,
  limitMb: null,
  time,
  memoryMb: 100,
  cpu: null,
});

test("keeps the last ten minutes of one start", () => {
  let history = addSample(undefined, sample(1000));
  history = addSample(history, sample(3000));
  expect(history.samples.map(({ time }) => time)).toEqual([1000, 3000]);
  history = addSample(history, sample(1000 + HISTORY_MS));
  expect(history.samples.map(({ time }) => time)).toEqual([3000, 1000 + HISTORY_MS]);
  // The server started again
  history = addSample(history, sample(2000 + HISTORY_MS, 2));
  expect(history.samples).toHaveLength(1);
});

test("skips the samples without a measure", () => {
  const samples = [
    { time: 1, memoryMb: 5, cpu: null },
    { time: 2, memoryMb: null, cpu: 0 },
  ];
  expect(pointsOf(samples, "cpu")).toEqual([{ time: 2, value: 0 }]);
  expect(pointsOf(samples, "memoryMb")).toEqual([{ time: 1, value: 5 }]);
});

test("puts the last sample at the right and never leaves the box", () => {
  const scale = { end: 120_000, minutes: 2, max: 50 };
  expect(place({ time: 120_000, value: 25 }, scale)).toEqual({ x: 100, y: 50 });
  expect(place({ time: 0, value: 80 }, scale)).toEqual({ x: 0, y: 0 });
});

test("shows more minutes as the samples arrive", () => {
  const minutes = (time: number) =>
    minutesOf([
      { time: 0, value: 1 },
      { time, value: 1 },
    ]);
  expect([minutesOf([]), minutes(2000), minutes(61_000), minutes(180_000), minutes(400_000)]).toEqual(
    [1, 1, 2, 5, 10],
  );
});

test("breaks the line while nobody was looking", () => {
  const times = (list: { time: number }[][]) => list.map((piece) => piece.map(({ time }) => time));
  const points = [0, 2000, 60_000, 62_000].map((time) => ({ time, value: 1 }));
  expect(times(piecesOf(points))).toEqual([
    [0, 2000],
    [60_000, 62_000],
  ]);
  expect(piecesOf([])).toEqual([]);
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
});
