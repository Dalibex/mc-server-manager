import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import * as api from "./api";
import { useCrashReport } from "./useCrashReport";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const reportOf = (closed: number) => ({ closed, text: `report ${closed}` }) as api.CrashReport;
const load = vi.spyOn(api, "crashReport");
let page: EventTarget & { hidden: boolean };

beforeEach(() => {
  load.mockReset().mockResolvedValue(reportOf(1));
  page = Object.assign(new EventTarget(), { hidden: false });
  vi.stubGlobal("window", new EventTarget());
  vi.stubGlobal("document", page);
});
afterEach(() => void vi.unstubAllGlobals());

const settle = () => new Promise((resolve) => setTimeout(resolve));

async function open() {
  const lines = shallowRef("the last lines");
  const busy = shallowRef(false);
  const willStart = shallowRef(true);
  const scope = effectScope();
  const report = scope.run(() =>
    useCrashReport({
      server: () => ({ path: "one" }) as api.Server,
      lines: () => lines.value,
      busy: () => busy.value,
      willStart: () => willStart.value,
    }),
  )!;
  await settle();
  return { lines, busy, willStart, report, close: () => scope.stop() };
}

test("looks again when the server can have closed again with the same lines", async () => {
  const { busy, willStart, report, close } = await open();
  expect(report.value).toEqual(reportOf(1));

  // The app started it, and it closed before the page could see it
  load.mockResolvedValue(reportOf(2));
  willStart.value = false;
  await settle();
  expect(report.value).toEqual(reportOf(2));

  // The same with a start of the user
  load.mockResolvedValue(reportOf(3));
  busy.value = true;
  await settle();
  expect(report.value).toEqual(reportOf(2));
  busy.value = false;
  await settle();
  expect(report.value).toEqual(reportOf(3));
  close();
});

test("looks again when somebody can see the window again", async () => {
  const { report, close } = await open();
  load.mockResolvedValue(reportOf(2));
  page.hidden = true;
  page.dispatchEvent(new Event("visibilitychange"));
  await settle();
  expect(report.value).toEqual(reportOf(1));
  page.hidden = false;
  page.dispatchEvent(new Event("visibilitychange"));
  await settle();
  expect(report.value).toEqual(reportOf(2));

  // A minimized window can count as visible for the page
  load.mockResolvedValue(reportOf(3));
  window.dispatchEvent(new Event("focus"));
  await settle();
  expect(report.value).toEqual(reportOf(3));

  close();
  load.mockClear();
  window.dispatchEvent(new Event("focus"));
  page.dispatchEvent(new Event("visibilitychange"));
  expect(load).not.toHaveBeenCalled();
});

test("keeps the last report when there is no other, and forgets a late answer", async () => {
  const { lines, report, close } = await open();
  load.mockRejectedValue("code:denied");
  lines.value = "others";
  await settle();
  expect(report.value).toEqual(reportOf(1));

  let answer = (_: api.CrashReport) => {};
  load.mockReturnValueOnce(new Promise((resolve) => (answer = resolve)));
  lines.value = "slow";
  await nextTick();
  load.mockResolvedValue(reportOf(3));
  lines.value = "fast";
  await settle();
  answer(reportOf(2));
  await settle();
  expect(report.value).toEqual(reportOf(3));
  close();
});
