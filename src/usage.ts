/** How far back the charts go. */
export const HISTORY_MS = 10 * 60_000;
/** Without a sample for this long, the line breaks: nobody was looking. */
const LONGEST_GAP_MS = 15_000;

export interface UsageSample {
  time: number;
  memoryMb: number | null;
  /** From 0 to 100, for the whole processor. */
  cpu: number | null;
}

export interface UsageHistory {
  /** When the server started, in milliseconds. */
  started: number;
  /** The memory that it can use, if the app knows it. */
  limitMb: number | null;
  samples: readonly UsageSample[];
}

/** Another start of the server is another history. */
export function addSample(
  history: UsageHistory | undefined,
  { started, limitMb, ...sample }: UsageSample & Omit<UsageHistory, "samples">,
): UsageHistory {
  const before = history?.started === started ? history.samples : [];
  const recent = before.filter(({ time }) => time > sample.time - HISTORY_MS);
  return { started, limitMb, samples: [...recent, sample] };
}

export interface ChartPoint {
  time: number;
  value: number;
}

export function pointsOf(samples: readonly UsageSample[], key: "memoryMb" | "cpu"): ChartPoint[] {
  return samples.flatMap((sample) => {
    const value = sample[key];
    return value === null ? [] : [{ time: sample.time, value }];
  });
}

/** The minutes that the chart shows. It starts with one, so that a new line is not a dot. */
export function minutesOf(points: readonly ChartPoint[]): number {
  if (!points.length) return 1;
  const time = points[points.length - 1].time - points[0].time;
  return [1, 2, 5].find((minutes) => time <= minutes * 60_000) ?? HISTORY_MS / 60_000;
}

/** The last sample goes at the right. */
export interface Scale {
  end: number;
  minutes: number;
  max: number;
}

/** Where a point goes in a box of 100 by 100. */
export function place(point: ChartPoint, { end, minutes, max }: Scale) {
  return {
    x: 100 - ((end - point.time) / (minutes * 60_000)) * 100,
    y: 100 - (Math.min(point.value, max) / max) * 100,
  };
}

/** The pieces of the line, which breaks where samples are missing. */
export function piecesOf(points: readonly ChartPoint[]): ChartPoint[][] {
  const pieces: ChartPoint[][] = [];
  let last: ChartPoint | undefined;
  for (const point of points) {
    if (last && point.time - last.time <= LONGEST_GAP_MS) pieces[pieces.length - 1].push(point);
    else pieces.push([point]);
    last = point;
  }
  return pieces;
}

/** The top of the chart for a percentage. A server uses little of a large processor, and its line
 * would be flat against 100. */
export function topOf(points: readonly ChartPoint[]): number {
  const peak = Math.max(0, ...points.map(({ value }) => value));
  return [10, 25, 50].find((top) => peak <= top * 0.9) ?? 100;
}

/** Writes a time such as `2 h 05 min 09 s`. The units are the same in every language. */
export function durationText(milliseconds: number): string {
  const total = Math.max(0, Math.floor(milliseconds / 1000));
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
