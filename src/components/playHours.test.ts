import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { createSSRApp, type Component } from "vue";
import { renderToString } from "vue/server-renderer";
import type { PlayerTime, PlayHour } from "../api";
import { i18n } from "../i18n";
import PlayerTimes from "./PlayerTimes.vue";
import PlayWeek from "./PlayWeek.vue";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../preferences", () => ({ preferences: { value: { showSkins: false } } }));

beforeEach(() => {
  vi.stubEnv("TZ", "Europe/Madrid");
  i18n.global.locale.value = "es";
  vi.useFakeTimers({ now: new Date(2026, 11, 31, 18) });
});
afterEach(() => {
  vi.unstubAllEnvs();
  vi.useRealTimers();
});

const render = (component: Component, props: Record<string, unknown>) =>
  renderToString(createSSRApp(component, props).use(i18n));
const all = (html: string, pattern: RegExp) => Array.from(html.matchAll(pattern), ([, text]) => text);

/** Some days from Saturday the 12th at midnight, with the players of each hour. */
const daysFrom = (count: number, players: (hour: number, day: number) => number): PlayHour[] =>
  Array.from({ length: count * 24 }, (_, index) => ({
    hour: Date.parse("2026-12-11T23:00Z") / 3_600_000 + index,
    minutes: 60,
    playerMinutes: 60 * players(index % 24, Math.floor(index / 24)),
  }));
const titlesOf = (html: string) => all(html, /<td[^>]* title="([^"]*)"/g);

test("the table says the data of each hour, without stops for the Tab key", async () => {
  const players: Record<number, number> = { 21: 3.5, 22: 1, 23: 0.01 };
  const hours = daysFrom(3, (hour, day) => (day ? 0 : (players[hour] ?? 0)));
  const html = await render(PlayWeek, { hours });
  const titles = titlesOf(html);
  expect(titles).toHaveLength(7 * 24);
  expect(titles[5 * 24 + 21]).toBe("Sábado, 21:00: 3,5 jugadores de media");
  expect(titles[5 * 24 + 22]).toBe("Sábado, 22:00: 1 jugador de media");
  expect(titles[5 * 24 + 23]).toBe("Sábado, 23:00: menos de 0,1 jugadores de media");
  expect(titles[6 * 24]).toBe("Domingo, 0:00: nadie");
  expect(titles[24]).toBe("Martes, 0:00: sin datos");
  expect(all(html, /<td[^>]*><span class="sr-only">([^<]*)</g)[5 * 24 + 21]).toBe(
    "3,5 jugadores de media",
  );
  expect(all(html, /<th scope="(col|row)"/g)).toHaveLength(24 + 7);
  expect(html).not.toMatch(/tabindex|<button|<a /);
});

test("a cell says how much the app measured when it is less than an hour", async () => {
  const hour = Date.parse("2026-12-12T20:00Z") / 3_600_000;
  const hours = [
    ...daysFrom(3, () => 0).filter((one) => one.hour !== hour && one.hour !== hour + 1),
    { hour, minutes: 1, playerMinutes: 10 },
    { hour: hour + 1, minutes: 12, playerMinutes: 0 },
  ];
  const html = await render(PlayWeek, { hours });
  const titles = titlesOf(html);
  expect(titles[5 * 24 + 21]).toBe("Sábado, 21:00: 10 jugadores de media (1 min medido)");
  expect(titles[5 * 24 + 22]).toBe("Sábado, 22:00: nadie (12 min medidos)");
  const classes = all(html, /<td class="([^"]*)" title/g);
  expect(classes[5 * 24 + 21]).toContain("bg-players-3");
  expect(html).toContain("Con estos datos, ninguna hora destaca con claridad.");
});

test("says when people play, and when some hours have no data", async () => {
  const evenings = (hour: number, day: number) =>
    hour === 20 ? 2 : hour === 21 ? (day % 7 ? 2 : 5) : 0;
  const hours = daysFrom(14, evenings);
  const usual = "Sobre todo de 20:00 a 22:00, y más que nunca los sábados de 21:00 a 22:00.";
  const html = await render(PlayWeek, { hours });
  expect(html).toContain(usual);
  expect(html).not.toContain("Hay horas sin datos");
  expect(await render(PlayWeek, { hours: hours.filter(({ hour }) => hour % 24) })).toContain(
    `${usual} Hay horas sin datos suficientes.`,
  );
  expect(await render(PlayWeek, { hours: daysFrom(14, (hour) => (hour === 20 ? 1 : 0)) })).toContain(
    "<p>Sobre todo de 20:00 a 21:00.</p>",
  );
  const always = daysFrom(14, (hour, day) => (hour === 21 && day % 7 === 0 ? 5 : 2));
  expect(await render(PlayWeek, { hours: always })).toContain(
    "<p>Cuando más se juega es los sábados de 21:00 a 22:00.</p>",
  );
});

test("an hour without data does not look like one without players", async () => {
  const html = await render(PlayWeek, { hours: daysFrom(3, () => 0) });
  const classes = all(html, /<td class="([^"]*)" title/g);
  expect(classes[5 * 24]).toContain("bg-line");
  expect(classes[5 * 24]).not.toContain("border");
  expect(classes[24]).toContain("border-dashed border-control");
  expect(html).toContain("Nadie ha jugado mientras la app medía.");
});

test("without three days of data, the page says that the app needs some days", async () => {
  const empty = await render(PlayWeek, { hours: [] });
  expect(empty).toContain("Lleva menos de 1 hora midiendo.");
  expect(empty).not.toContain("<table");
  expect(await render(PlayWeek, { hours: daysFrom(2, () => 1) })).toContain(
    "Lleva 48 horas midiendo.",
  );
  i18n.global.locale.value = "en";
  expect(await render(PlayWeek, { hours: daysFrom(1, () => 1).slice(0, 1) })).toContain(
    "It has measured for 1 hour.",
  );
});

const player = (name: string | null, hours: number, lastSeen: Date | null): PlayerTime => ({
  name,
  uuid: `${name} ${hours}`,
  played: hours * 3600,
  lastSeen: lastSeen && lastSeen.getTime() / 1000,
});

test("the list says who plays now and when the others were here", async () => {
  const times = [
    player("Ana", 40, new Date(2026, 11, 31, 9)),
    player("Leo", 20, new Date(2026, 11, 31, 9)),
    player("Bob", 10, new Date(2026, 11, 27, 9)),
    player("Eva", 4.5, new Date(2026, 10, 2, 9)),
    player(null, 1, null),
  ];
  const html = await render(PlayerTimes, { times, online: [{ name: "ana", uuid: null }] });
  const rows = all(html, /<li[^>]*>(.*?)<\/li>/gs).map((row) =>
    row.replace(/<svg.*?<\/svg>/gs, "").replace(/<[^>]*>/g, " ").replace(/\s+/g, " ").trim(),
  );
  expect(rows).toEqual([
    "Ana Jugando ahora 40 h",
    "Leo Estuvo hoy 20 h",
    "Bob Estuvo el domingo 10 h",
    "Eva Estuvo el 2 nov 2026 4 h 30 min",
    "Jugador desconocido 1 h",
  ]);
  expect(all(html, /width:([\d.]+)%/g)).toEqual(["100", "50", "25", "11.25", "2.5"]);
  expect(html).not.toContain("<button");
});

test("the list shows ten players and a button for thirty more", async () => {
  const players = (count: number) =>
    Array.from({ length: count }, (_, index) => player(`P${index}`, count - index, null));
  const html = await render(PlayerTimes, { times: players(12), online: [] });
  expect(all(html, /(<li)/g)).toHaveLength(10);
  expect(html).toContain("Mostrar 2 más");
  expect(await render(PlayerTimes, { times: players(60), online: [] })).toContain("Mostrar 30 más");
  // The server has not written them yet
  expect(await render(PlayerTimes, { times: [], online: [] })).toContain("Todavía no hay horas.");
});
