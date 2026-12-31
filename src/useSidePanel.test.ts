import { beforeEach, expect, test, vi } from "vitest";
import { effectScope } from "vue";

const stored = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (key: string) => stored.get(key) ?? null,
  setItem: (key: string, value: string) => stored.set(key, value),
});

let resized = () => {};
vi.stubGlobal("addEventListener", (_: string, listener: () => void) => (resized = listener));
vi.stubGlobal("removeEventListener", () => {});

function setWindow(width: number) {
  vi.stubGlobal("innerWidth", width);
  resized();
}

/** Each call is a new start of the app. */
async function open(windowWidth = 1100) {
  setWindow(windowWidth);
  vi.resetModules();
  const { useSidePanel } = await import("./useSidePanel");
  return effectScope().run(useSidePanel)!;
}

beforeEach(() => stored.clear());

test("remembers the width, also while the panel is collapsed", async () => {
  const first = await open();
  expect([first.width.value, first.isCollapsed.value]).toEqual([240, false]);
  first.resize(300.4);
  first.toggle();
  first.save();
  const second = await open();
  expect([second.width.value, second.isCollapsed.value]).toEqual([64, true]);
  second.toggle();
  expect(second.width.value).toBe(300);
});

test("the open panel has limits, and the server always has more room than it", async () => {
  const wide = await open(1600);
  wide.resize(150);
  expect(wide.width.value).toBe(192);
  wide.resize(900);
  expect(wide.width.value).toBe(420);
  const narrow = await open(760);
  narrow.resize(900);
  expect(narrow.width.value).toBe(342);
});

test("a smaller window makes the panel narrower, and a larger one gives the width back", async () => {
  const { width, highest, resize } = await open();
  resize(420);
  setWindow(760);
  expect([width.value, highest.value]).toEqual([342, 342]);
  setWindow(1100);
  expect(width.value).toBe(420);
});

test("the border collapses the panel and opens it again", async () => {
  const { width, isCollapsed, resize } = await open();
  resize(100);
  expect([width.value, isCollapsed.value]).toEqual([64, true]);
  resize(140);
  expect([width.value, isCollapsed.value]).toEqual([192, false]);
});

test("starts with a good width after a strange value", async () => {
  for (const text of ["", "wide", "NaN open", "-5 open", "99999 open"]) {
    stored.set("side-panel", text);
    const { width, isCollapsed } = await open();
    expect(width.value).toBeGreaterThanOrEqual(192);
    expect(width.value).toBeLessThanOrEqual(420);
    expect(isCollapsed.value).toBe(false);
  }
});
