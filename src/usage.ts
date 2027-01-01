import type { UsagePoint } from "./api";

/** The minutes that the user can choose. */
export const RANGES = [10, 60, 24 * 60] as const;
export type Range = (typeof RANGES)[number];

/** Without a point for this long, the line breaks: the app was closed, or the server. */
const SHORTEST_GAP_S = 90;

export interface ChartPoint {
  /** In seconds since 1970. */
  time: number;
  value: number;
}

/** The memory in megabytes, or the processor as a percentage. */
export function pointsOf(points: readonly UsagePoint[], key: "memory" | "cpu"): ChartPoint[] {
  return points.flatMap(({ time, memoryMb, cpuPermille }) => {
    const value = key === "memory" ? memoryMb : cpuPermille;
    return value === null ? [] : [{ time, value: key === "memory" ? value : value / 10 }];
  });
}

/** The minutes that the chart shows. It grows with the first points up to the range, so that a new
 * line is not a dot. */
export function minutesOf(first: number | undefined, now: number, range: Range): number {
  const time = first === undefined ? 0 : now - first;
  const steps = [1, 2, 5, 10, 20, 30, 60, 180, 360, 720];
  return steps.find((minutes) => minutes < range && time <= minutes * 60) ?? range;
}

/** The end goes at the right. */
export interface Scale {
  end: number;
  minutes: number;
  max: number;
}

/** Where a point goes in a box of 100 by 100. */
export function place(point: ChartPoint, { end, minutes, max }: Scale) {
  return {
    x: 100 - ((end - point.time) / (minutes * 60)) * 100,
    y: 100 - (Math.min(point.value, max) / max) * 100,
  };
}

const gapOf = (step: number) => Math.max(SHORTEST_GAP_S, step * 2.5);

/** The last point, if it is still true at the end of the chart. The server can be closed since
 * then. */
export function lastOf(points: readonly ChartPoint[], end: number, step: number) {
  const last = points[points.length - 1];
  return last && end - last.time <= gapOf(step) ? last : null;
}

/** The pieces of the line, which breaks where points are missing. `step` is the usual time between
 * two of them. */
export function piecesOf(points: readonly ChartPoint[], step: number): ChartPoint[][] {
  const gap = gapOf(step);
  const pieces: ChartPoint[][] = [];
  let last: ChartPoint | undefined;
  for (const point of points) {
    if (last && point.time - last.time <= gap) pieces[pieces.length - 1].push(point);
    else pieces.push([point]);
    last = point;
  }
  return pieces;
}

/** An amount of time as `10 min` or `24 h`. */
export const rangeText = (minutes: number) =>
  minutes < 60 ? `${minutes} min` : `${minutes / 60} h`;

/** The top of the chart for a percentage. A server uses little of a large processor, and its line
 * would be flat against 100. */
export function topOf(points: readonly ChartPoint[]): number {
  const peak = Math.max(0, ...points.map(({ value }) => value));
  return [10, 25, 50].find((top) => peak <= top * 0.9) ?? 100;
}

const YEAR = 365 * 86_400;

/** Writes a time such as `2 h 05 min 09 s`. The units are the same in every language, except the
 * years, and `yearsText` writes them. */
export function durationText(milliseconds: number, yearsText?: (years: number) => string): string {
  const total = Math.max(0, Math.floor(milliseconds / 1000));
  const years = Math.floor(total / YEAR);
  if (yearsText && years) {
    return `${yearsText(years)} ${durationText((total % YEAR) * 1000)}`;
  }
  const units = [
    [Math.floor(total / 86_400), "d"],
    [Math.floor(total / 3600) % 24, "h"],
    [Math.floor(total / 60) % 60, "min"],
    [total % 60, "s"],
  ] as const;
  const first = units.findIndex(([amount]) => amount > 0);
  return units
    .slice(first === -1 ? units.length - 1 : first)
    .map(([amount, unit], index) => `${String(amount).padStart(index ? 2 : 1, "0")} ${unit}`)
    .join(" ");
}

/** Writes a time without seconds, such as `2 h 5 min`, or only its largest unit if it `isRough`. It is
 * null before the first minute. */
export function stayText(milliseconds: number, isRough = false): string | null {
  const minutes = Math.floor(milliseconds / 60_000);
  const units = [
    [Math.floor(minutes / 1440), "d"],
    [Math.floor(minutes / 60) % 24, "h"],
    [minutes % 60, "min"],
  ] as const;
  const first = units.findIndex(([amount]) => amount > 0);
  if (first === -1) return null;
  return units
    .slice(first, first + (isRough ? 1 : 2))
    .filter(([amount]) => amount > 0)
    .map(([amount, unit]) => `${amount} ${unit}`)
    .join(" ");
}
