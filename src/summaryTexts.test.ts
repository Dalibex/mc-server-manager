import { afterEach, expect, test, vi } from "vitest";
import { createSSRApp, shallowRef, type Component } from "vue";
import { renderToString } from "vue/server-renderer";
import type { Backup, CrashReport, Server, ServerState } from "./api";
import PlayersNow from "./components/PlayersNow.vue";
import ServerBackups from "./components/ServerBackups.vue";
import ServerCrash from "./components/ServerCrash.vue";
import ServerHealth from "./components/ServerHealth.vue";
import { i18n } from "./i18n";
import type { Inside } from "./playersNow";
import type { useBackUp } from "./useBackUp";

vi.hoisted(() => vi.stubGlobal("localStorage", { getItem: () => null }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => new ArrayBuffer(0)) }));
vi.mock("./useBackups", () => ({ useBackups: () => ({ backups, areAutomatic }) }));
vi.mock("./useCrashReport", () => ({ useCrashReport: () => report }));
/** Why the last backup could not begin, because nobody can press a button here. */
const startError = vi.hoisted(() => ({ text: null as string | null }));
vi.mock("./useBackUp", async (load) => {
  const real = await load<{ useBackUp: typeof useBackUp }>();
  const withError: typeof useBackUp = (options) => {
    options.error.value = startError.text;
    return real.useBackUp(options);
  };
  return { ...real, useBackUp: withError };
});

/** The ones that the core would give. */
const backups = shallowRef<readonly Backup[] | null>();
const areAutomatic = shallowRef(false);
const report = shallowRef<CrashReport | null>(null);

afterEach(() => {
  startError.text = null;
  areAutomatic.value = false;
});

const NOW = 10 * 3_600_000;
const minutesAgo = (minutes: number) => NOW / 1000 - minutes * 60;

async function htmlOf(component: Component, props: object, locale: "es" | "en") {
  i18n.global.locale.value = locale;
  return renderToString(createSSRApp(component, { now: NOW, ...props }).use(i18n));
}
/** What a person reads, with one space between the parts. */
async function textOf(component: Component, props: object, locale: "es" | "en") {
  const html = await htmlOf(component, props, locale);
  return html
    .replace(/<!--.*?-->/g, "")
    .replace(/<[^>]+>/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

const server = { name: "Friends", path: "/one", data: "/one", problem: null } as Server;
const running = {
  state: "running",
  control: "console",
  players: null,
  delays: { recent: 0, longestMs: 0, sinceStart: 0 },
  visits: [],
  savingIsOff: false,
  error: null,
  work: null,
  result: null,
  recovered: null,
} as unknown as ServerState;
const delays = (recent: number, sinceStart = recent, longestMs = 2500) => ({
  delays: { recent, longestMs, sinceStart },
});
const NO_COMMANDS =
  "La app no puede pedirle que guarde, porque se abrió fuera y no tiene RCON. Apágalo para hacer la copia.";
const own = (minutes: number) =>
  ({ fileName: "mcsm-auto-1.zip", modified: minutesAgo(minutes) }) as Backup;

function health(state: Partial<ServerState>, locale: "es" | "en", props: object = {}) {
  const known = { closed: null, hasFailed: false, hasWorld: true };
  const all = { server, state: { ...running, ...state }, ...known };
  return textOf(ServerHealth, { ...all, ...props }, locale);
}

test("the card of a server that is doing well", async () => {
  backups.value = [own(48)];
  expect(await health({}, "es")).toBe(
    "Va bien Sin tirones desde que terminó de abrir. La última copia comprobada es de hace 48 minutos. Hacer copia ahora",
  );
  expect(await health({}, "en")).toBe(
    "Doing well No lag since it finished opening. The last checked backup is from 48 minutes ago. Back up now",
  );
  backups.value = [{ ...own(5), fileName: "world.zip" }, own(48)];
  expect(await health({ ...delays(0, 3) }, "es")).toBe(
    "Va bien Sin tirones en los últimos 10 minutos. Antes se ha retrasado 3 veces. La última copia comprobada es de hace 48 minutos. Hay una más nueva de otro programa, de hace 5 minutos, y la app no la ha comprobado. Hacer copia ahora",
  );
});

test("the card of a server that needs attention", async () => {
  backups.value = [own(48 * 60)];
  const result = { kind: "backup", error: { code: "diskFull" }, time: minutesAgo(5) } as const;
  const slow = { ...delays(5, 9), result };
  expect(await health(slow, "es")).toBe(
    "Va lento La última copia ha fallado Se ha retrasado 5 veces en los últimos 10 minutos. La última copia comprobada es de hace 2 días. Hacer copia ahora",
  );
  expect(await health(slow, "en")).toBe(
    "Running slowly The last backup failed It has fallen behind 5 times in the last 10 minutes. The last checked backup is from 2 days ago. Back up now",
  );
  expect(await health({ ...delays(1, 1, 12_900), savingIsOff: true }, "es")).toBe(
    "Ya no guarda solo Va lento Escribe save-on en su consola para que vuelva a guardar solo. Se ha retrasado 12 segundos de golpe en los últimos 10 minutos. La última copia comprobada es de hace 2 días. Hacer copia ahora",
  );
  backups.value = [];
  expect(await health(delays(1), "es")).toBe(
    "La app no encuentra ninguna copia Se ha retrasado 1 vez en los últimos 10 minutos. Hacer copia ahora",
  );
  expect(await health(delays(0, 3), "en")).toBe(
    "The app finds no backups No lag in the last 10 minutes. Before that, it fell behind 3 times. Back up now",
  );
  backups.value = [own(12 * 24 * 60)];
  expect(await health({}, "es")).toBe(
    "La última copia comprobada es de hace 12 días Sin tirones desde que terminó de abrir. Hacer copia ahora",
  );
  expect(await health({}, "en")).toBe(
    "The last checked backup is from 12 days ago No lag since it finished opening. Back up now",
  );
  areAutomatic.value = true;
  expect(await health({}, "es")).toBe(
    "Va bien Sin tirones desde que terminó de abrir. La última copia comprobada es de hace 12 días. Hacer copia ahora",
  );
});

test("the card of a server that the app has started again", async () => {
  const now = new Date(2026, 11, 31, 10).getTime();
  backups.value = [{ ...own(48), modified: now / 1000 - 48 * 60 }];
  const closedAt = (day: number, hour: number, times = 1) => ({
    recovered: { closed: new Date(2026, 11, day, hour, 12).getTime() / 1000, times, lines: "one" },
  });
  const title = "Se cerró solo y la app lo volvió a encender";
  const rest =
    "Sin tirones desde que terminó de abrir. La última copia comprobada es de hace 48 minutos. Ver por qué Entendido Hacer copia ahora";
  expect(await health(closedAt(31, 3), "es", { now })).toBe(`${title} Hoy a las 3:12. ${rest}`);
  expect(await health(closedAt(30, 1, 3), "es", { now })).toBe(
    `${title} Ayer a la 1:12. Van 3 veces seguidas. ${rest}`,
  );
  expect(await health(closedAt(28, 3), "es", { now })).toBe(
    `${title} El 28 dic 2026 a las 3:12. ${rest}`,
  );
  expect(await health(closedAt(31, 3, 2), "en", { now })).toBe(
    "It closed by itself, and the app started it again Today at 3:12 AM. That makes 2 times in a row. No lag since it finished opening. The last checked backup is from 48 minutes ago. See why OK Back up now",
  );
  // Another problem can be the title
  expect(await health({ ...closedAt(31, 3), savingIsOff: true }, "es", { now })).toBe(
    `Ya no guarda solo ${title}. Hoy a las 3:12. Escribe save-on en su consola para que vuelva a guardar solo. ${rest}`,
  );
});

test("the explanation says whether the server is open again", async () => {
  report.value = {
    cause: { kind: "outOfMemory" },
    closed: NOW / 1000,
    ran: 3600,
    saved: null,
    mayHaveLostChanges: true,
    text: "report",
  };
  const props = { server, lines: "the last lines", busy: false, willStart: false };
  const again = "La app ya lo ha vuelto a encender.";
  const off = await textOf(ServerCrash, props, "es");
  expect(off).toMatch(/^El server se ha quedado sin memoria .* Dale más memoria .* the last lines$/);
  expect(off).not.toContain(again);
  const open = await textOf(ServerCrash, { ...props, isOpenAgain: true }, "es");
  expect(open).toMatch(/^El server se ha quedado sin memoria .* Dale más memoria .* the last lines$/);
  expect(open).toContain(again);
  expect(open).toContain("Copiar informe");
  // The rest is still true without the report
  report.value = null;
  expect(await textOf(ServerCrash, { ...props, isOpenAgain: true }, "es")).toMatch(
    /^El server se ha cerrado solo La app ya lo ha vuelto a encender\./,
  );
});

test("a server that does not save says what to do", async () => {
  backups.value = [own(48)];
  const off = { savingIsOff: true, delays: null } as const;
  expect(await health(off, "en")).toBe(
    "It does not save by itself any more Write save-on in its console, so that it saves by itself again. The last checked backup is from 48 minutes ago. Back up now",
  );
  expect(await health({ ...off, control: "none" }, "es")).toBe(
    `Ya no guarda solo Apágalo y vuelve a encenderlo para que guarde solo, porque la app no tiene su consola. La última copia comprobada es de hace 48 minutos. Hacer copia ahora ${NO_COMMANDS}`,
  );
});

test("the card says nothing about what the app cannot know", async () => {
  backups.value = [{ ...own(60), fileName: "world.zip" }];
  const outside = { delays: null, control: "none" } as const;
  expect(await health(outside, "es")).toBe(
    `Está encendido Hay una copia de hace 1 hora, pero la app no sabe si está entera. Hacer copia ahora ${NO_COMMANDS}`,
  );
  const volume = { server: { ...server, data: null } };
  backups.value = [];
  expect(await health({ delays: null }, "es", volume)).toBe("Está encendido");
  expect(await health({ delays: null }, "en", volume)).toBe("It is running");
  // It is still looking
  backups.value = undefined;
  expect(await health({}, "es")).toBe("");
});

/** The card of the summary and the tab of the backups have the same button. */
const places = [
  ["the card", (state: ServerState) => ({ component: ServerHealth, props: { state } })],
  ["the tab", (state: ServerState) => ({ component: ServerBackups, props: { state } })],
] as const;

test.each(places)("the button of %s says why it cannot create a backup", async (_, place) => {
  backups.value = [own(48)];
  const open = async (state: Partial<ServerState>) => {
    const { component, props } = place({ ...running, ...state } as ServerState);
    const all = { server, closed: null, hasFailed: false, hasWorld: true, ...props };
    const html = await htmlOf(component, all, "es");
    const [button] = html.match(/<button[^>]*>\s*Hacer copia ahora/) ?? [];
    return { html, isEnabled: button?.includes('aria-disabled="false"') };
  };
  const good = await open({});
  expect(good.isEnabled).toBe(true);
  expect(good.html).not.toContain(NO_COMMANDS);
  const outside = await open({ control: "none" });
  expect(outside.isEnabled).toBe(false);
  expect(outside.html).toContain(NO_COMMANDS);
  // The bar of the work says it already
  const working = await open({ work: { kind: "backup", stage: null, percent: 0 } });
  expect(working.isEnabled).toBe(false);
  expect(working.html).not.toContain("Espera a que");

  startError.text = "Otro server con el mismo mundo está encendido: Creativo";
  const broken = await open({});
  expect(broken.html).toMatch(/role="alert"[^>]*>Otro server con el mismo mundo/);
  expect(broken.isEnabled, "the user can try again").toBe(true);
});

test("a backup that could not begin lowers the mood of the card", async () => {
  backups.value = [own(48)];
  startError.text = "No queda espacio en el disco.";
  expect(await health({}, "es")).toBe(
    "No se ha podido empezar la copia Sin tirones desde que terminó de abrir. La última copia comprobada es de hace 48 minutos. Hacer copia ahora No queda espacio en el disco. Entendido",
  );
  // The card stays with the answer, although the server closes meanwhile
  const stopping = { state: "stopping", reason: null } as const;
  expect(await health(stopping, "en")).toBe(
    "The backup could not begin Back up now Wait until the server is fully running or stopped. No queda espacio en el disco. OK",
  );
  startError.text = null;
  expect(await health(stopping, "en")).toBe("");
});

test("a screen reader only hears the title", async () => {
  backups.value = [own(48)];
  const props = { server, state: running, closed: null, hasFailed: false, hasWorld: true };
  const html = await htmlOf(ServerHealth, props, "es");
  expect(html.match(/(?:role="status"|aria-live)[^>]*>[^<]*/g)).toEqual(['role="status">Va bien']);
});

function playing(inside: Partial<Inside>, locale: "es" | "en") {
  const nobody: Inside = { players: [], count: 0, max: 20, told: NOW };
  return textOf(PlayersNow, { inside: { ...nobody, ...inside } }, locale);
}
const player = (name: string, minutes: number, isAtLeast = false) => ({
  name,
  uuid: null,
  visit: { name, since: minutesAgo(minutes), isAtLeast },
});

test("the players with the time that they have been in", async () => {
  const players = [
    player("Ana", 150, true),
    player("Bob", 125),
    player("Leo", 0.5, true),
    player("Zoe", 0.5),
    { name: "New", uuid: null, visit: null },
  ];
  const inside = { players, count: 8 };
  expect(await playing(inside, "es")).toBe(
    "Jugando ahora 8 / 20 Ana más de 2 h Bob 2 h 5 min Leo Ya estaba dentro Zoe Acaba de entrar New Conectado y 3 más",
  );
  expect(await playing(inside, "en")).toBe(
    "Playing now 8 / 20 Ana more than 2 h Bob 2 h 5 min Leo Was already in Zoe Has just joined New Connected and 3 more",
  );
});

test("one line when there is no name to show", async () => {
  expect(await playing({}, "es")).toBe("Jugando ahora Nadie 0 / 20");
  expect(await playing({ count: 1 }, "es")).toBe(
    "Jugando ahora 1 jugador. El server no dice su nombre. 1 / 20",
  );
  expect(await playing({ count: 3 }, "en")).toBe(
    "Playing now 3 players. The server does not say their names. 3 / 20",
  );
  expect(await playing({ count: null, max: null }, "es")).toBe(
    "Jugando ahora El server no dice quién está dentro",
  );
});
