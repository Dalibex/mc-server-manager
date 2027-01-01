import { beforeEach, expect, test, vi } from "vitest";
import type { Task, TaskAction, TaskState } from "./api";
import { i18n } from "./i18n";
import { useTaskTexts } from "./taskTexts";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
// The texts are the ones of the app, without a page
vi.mock("vue-i18n", async (original) => ({
  ...(await original<typeof import("vue-i18n")>()),
  useI18n: () => i18n.global,
}));

const NIGHT = { id: "a", isOn: true, days: [1, 2, 3, 4, 5, 6, 7], hour: 5, minute: 0 };
const restart = (warnMinutes: number, waitsForPlayers: boolean): TaskAction => ({
  kind: "restart",
  warnMinutes,
  waitsForPlayers,
});
const task = (changes: Partial<typeof NIGHT> = {}, action = restart(10, true)): Task => ({
  ...NIGHT,
  ...changes,
  ...action,
});

beforeEach(() => void (i18n.global.locale.value = "es"));

test("says on which days and at what time", () => {
  const { whenText } = useTaskTexts();
  expect(whenText(task())).toBe("Todos los días a las 5:00");
  expect(whenText(task({ days: [5, 4, 3, 2, 1] }))).toBe("De lunes a viernes a las 5:00");
  expect(whenText(task({ days: [7, 6], hour: 1, minute: 5 }))).toBe(
    "Los sábados y domingos a la 1:05",
  );
  expect(whenText(task({ days: [1, 3, 5], hour: 20 }))).toBe(
    "Los lunes, miércoles y viernes a las 20:00",
  );
  expect(whenText(task({ days: [2], hour: 0 }))).toBe("Los martes a las 0:00");
  i18n.global.locale.value = "en";
  expect(whenText(task({ days: [2, 4] }))).toMatch(/^On Tuesdays and Thursdays at 5:00\sAM$/);
});

test("says what it does, and warns about a restart that nobody expects", () => {
  const { whatText } = useTaskTexts();
  const textOf = (action: TaskAction) => whatText(task({}, action));
  expect(textOf(restart(10, true))).toBe(
    "Avisa en el chat 10 minutos antes, y espera si hay alguien.",
  );
  expect(textOf(restart(30, false))).toBe("Avisa en el chat 30 minutos antes.");
  expect(textOf(restart(0, true))).toBe("Espera si hay alguien.");
  expect(textOf(restart(0, false))).toBe("No avisa ni espera si hay alguien.");
  expect(textOf({ kind: "message", text: "Hola {a} | @b" })).toBe(
    "Escribe en el chat: Hola {a} | @b",
  );
});

test("says how it went the last time", () => {
  const { resultText } = useTaskTexts();
  const now = new Date(2026, 11, 31, 9).getTime();
  const seconds = (day: number, hour: number) => new Date(2026, 11, day, hour).getTime() / 1000;
  const textOf = (state: Pick<TaskState, "last" | "now">) =>
    resultText({ ...task(), ...state }, now);
  const went = (day: number, outcome: NonNullable<TaskState["last"]>["outcome"]) =>
    textOf({ last: { time: seconds(day, 5), outcome }, now: null });

  expect(textOf({ last: null, now: null })).toBeNull();
  expect(went(31, { code: "done" })).toBe("Última vez: hoy a las 5:00");
  expect(went(28, { code: "done" })).toBe("Última vez: 28 dic 2026 a las 5:00");
  expect(went(30, { code: "appClosed" })).toBe(
    "No se hizo ayer a las 5:00: la app estaba cerrada",
  );
  expect(went(31, { code: "players" })).toBe("No se hizo hoy a las 5:00: había gente jugando");
  expect(went(31, { code: "failed", detail: "code:unsupported" })).toBe(
    "No se hizo hoy a las 5:00: La app no puede hacerlo con este server.",
  );
  // What it does now matters more
  const last = { time: seconds(30, 5), outcome: { code: "done" } } as const;
  expect(textOf({ last, now: { state: "running" } })).toBe("En marcha");
  expect(textOf({ last, now: { state: "waiting", until: seconds(31, 8) } })).toContain(
    "como mucho hasta las 8:00.",
  );
});
