import type { PlayHour } from "./api";

const MINUTE_MS = 60_000;
/** The user can choose from here when to restart a server, so the page says nothing with less data
 * than this: a whole day, in parts of three different days. */
const ENOUGH_MINUTES = 24 * 60;
const ENOUGH_DATES = 3;
/** With less, one short visit would look like a full hour. */
const ENOUGH_OF_HOUR = 30;
/** The days of the week that an hour needs, because the usual hours are the ones of every day. */
const ENOUGH_DAYS = 4;
/** One evening is not a habit. */
const HABIT_DATES = 2;
/** The usual hours have most of the players, and they are not half of the day. */
const MOST = 0.75;
const LONGEST_RANGE = 10;
/** How many times more players than the other hours. The best hour only competes with the next one,
 * and the usual hours with the average of the rest. */
const CLEAR_BEST = 1.25;
const CLEAR_RANGE = 2;

/** An hour of the week. Monday is day 0. */
export interface WeekHour {
  day: number;
  hour: number;
}

/** What the app measured in one hour of the week. */
export interface Cell {
  /** The average of players. */
  average: number;
  minutes: number;
  /** The days of the calendar when somebody played in that hour. */
  playedDates: ReadonlySet<string>;
}

/** The hours of each day, from Monday. An hour is null if the app never measured it. */
export type Week = readonly (readonly (Cell | null)[])[];

/** An hour of one day of the calendar. */
interface DateHour extends WeekHour {
  date: string;
  minutes: number;
  playerMinutes: number;
}

const isEnough = ({ minutes }: { minutes: number }) => minutes >= ENOUGH_OF_HOUR;

/** The measured hours in the time of this computer. */
function dateHoursOf(hours: readonly PlayHour[]): DateHour[] {
  const found = new Map<string, DateHour>();
  for (const { hour, minutes, playerMinutes } of hours) {
    // In some places, the clock differs in half an hour or in a quarter, so one hour of the core is
    // in two hours here. Nobody knows in which part of it the players were.
    for (const quarter of [0, 15, 30, 45]) {
      const moment = new Date((hour * 60 + quarter) * MINUTE_MS);
      const date = moment.toDateString();
      const place = { date, day: (moment.getDay() + 6) % 7, hour: moment.getHours() };
      const key = `${date} ${place.hour}`;
      const one = found.get(key) ?? { ...place, minutes: 0, playerMinutes: 0 };
      one.minutes += minutes / 4;
      one.playerMinutes += playerMinutes / 4;
      found.set(key, one);
    }
  }
  return [...found.values()];
}

/** Joins the measured hours in one week. */
export function weekOf(hours: readonly PlayHour[]): Week {
  const week = Array.from({ length: 7 }, () =>
    Array.from({ length: 24 }, () => ({
      minutes: 0,
      playerMinutes: 0,
      playedDates: new Set<string>(),
    })),
  );
  for (const one of dateHoursOf(hours)) {
    const cell = week[one.day][one.hour];
    cell.minutes += one.minutes;
    cell.playerMinutes += one.playerMinutes;
    if (one.playerMinutes && isEnough(one)) cell.playedDates.add(one.date);
  }
  return week.map((day) =>
    day.map(({ minutes, playerMinutes, playedDates }) =>
      minutes ? { average: playerMinutes / minutes, minutes, playedDates } : null,
    ),
  );
}

/** The hours with enough data to compare them. */
const knownCells = (cells: readonly (Cell | null)[]) =>
  cells.filter((cell): cell is Cell => cell !== null && isEnough(cell));

/** What the strongest color means. With less than one player, a server is never busy. */
export const topOf = (week: Week) =>
  Math.max(1, ...knownCells(week.flat()).map(({ average }) => average));

/** The step of color of an hour, from 0 for nobody to 4 for the top. Some minutes with many players
 * do not get the strongest one. */
export const stepOf = (cell: Cell, top: number) =>
  Math.min(isEnough(cell) ? 4 : 3, Math.ceil((cell.average / top) * 4));

export type Summary =
  /** The app has measured too little. */
  | { kind: "early"; hours: number }
  | { kind: "nobody" }
  | {
      kind: "played";
      /** The usual hours, if there are any. They end when `to` begins. */
      range: { from: number; to: number } | null;
      /** The hour with the most players, if there is only one. */
      best: WeekHour | null;
      /** Whether nobody knows what happens in some hours. */
      hasGaps: boolean;
    };

export function summaryOf(hours: readonly PlayHour[]): Summary {
  const measured = hours.reduce((sum, { minutes }) => sum + minutes, 0);
  const dates = new Set(dateHoursOf(hours).filter(isEnough).map(({ date }) => date));
  if (measured < ENOUGH_MINUTES || dates.size < ENOUGH_DATES) {
    return { kind: "early", hours: Math.floor(measured / 60) };
  }
  const week = weekOf(hours);
  if (week.flat().every((cell) => !cell?.average)) return { kind: "nobody" };
  return {
    kind: "played",
    range: rangeOf(week),
    best: bestOf(week),
    hasGaps: knownCells(week.flat()).length < week.flat().length,
  };
}

function bestOf(week: Week): WeekHour | null {
  const known = week.flatMap((day, index) =>
    day.flatMap((cell, hour) => (cell && isEnough(cell) ? [{ ...cell, day: index, hour }] : [])),
  );
  if (!known.length) return null;
  const [best, ...others] = known.sort((one, other) => other.average - one.average);
  const next = others.length ? others[0].average : 0;
  const isClear = best.average >= next * CLEAR_BEST;
  return isClear && best.playedDates.size >= HABIT_DATES ? { day: best.day, hour: best.hour } : null;
}

const total = (hours: readonly { average: number }[]) =>
  hours.reduce((sum, { average }) => sum + average, 0);

/** The shortest part of the day with most of the players, if it is clear. */
function rangeOf(week: Week) {
  const byHour = Array.from({ length: 24 }, (_, hour) => {
    // Without the days that nobody measured, because they are not days without players
    const days = knownCells(week.map((day) => day[hour]));
    const isKnown = days.length >= ENOUGH_DAYS;
    return {
      hour,
      isKnown,
      average: isKnown ? total(days) / days.length : 0,
      playedDates: days.flatMap(({ playedDates }) => [...playedDates]),
    };
  });
  const enough = total(byHour) * MOST;
  for (let length = 1; length <= LONGEST_RANGE; length++) {
    // A range can go on after midnight
    const ranges = byHour.map((_, from) =>
      Array.from({ length }, (_, index) => byHour[(from + index) % 24]),
    );
    const range = ranges.reduce((one, other) => (total(other) > total(one) ? other : one));
    if (total(range) < enough) continue;
    const rest = byHour.filter((one) => one.isKnown && !range.includes(one));
    const isClear =
      rest.length > 0 && total(range) / length >= (total(rest) / rest.length) * CLEAR_RANGE;
    const dates = new Set(range.flatMap(({ playedDates }) => playedDates));
    const isKnown = range.every((one) => one.isKnown);
    if (!isClear || !isKnown || dates.size < HABIT_DATES) return null;
    return { from: range[0].hour, to: (range[0].hour + length) % 24 };
  }
  return null;
}

/** Any moment with this day and this hour, to write them in the language of the app. */
export const momentOf = ({ day, hour }: WeekHour) =>
  // It was a Monday
  new Date(2024, 0, 1 + day, hour);

/** Writes the time of a player, such as `3 h 20 min`. After ten hours, the minutes say little. */
export function playedText(seconds: number, format: (hours: number) => string): string {
  const minutes = Math.floor(seconds / 60);
  if (!minutes) return "< 1 min";
  const hours = Math.floor(minutes / 60);
  if (!hours) return `${minutes} min`;
  const rest = hours < 10 ? minutes % 60 : 0;
  return rest ? `${hours} h ${rest} min` : `${format(hours)} h`;
}
