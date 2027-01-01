import { expect, test } from "vitest";
import type { PanelOrder, Server } from "./api";
import {
  addGroup,
  arrange,
  forgetServer,
  isSamePlace,
  moveGroup,
  moveServer,
  NO_ORDER,
  removeGroup,
  renameGroup,
  serversInOrder,
  stepOfGroup,
  stepOfServer,
  toggleGroup,
} from "./panelOrder";

const list = (...paths: string[]) => paths.map((path) => ({ path }) as Server);
const group = (id: number, name: string, servers: string[], isClosed = false) => ({
  id,
  name,
  isClosed,
  servers,
});
const order = (loose: string[], ...groups: ReturnType<typeof group>[]): PanelOrder => ({
  groups,
  loose,
});

/** What the panel shows, such as "Fabric: a b | c". */
function shown(current: PanelOrder, servers: readonly Server[]) {
  const { groups, loose } = arrange(current, servers);
  const names = (items: readonly Server[]) => items.map(({ path }) => path).join(" ");
  return [...groups.map((item) => `${item.name}: ${names(item.servers)}`), names(loose)].join(" | ");
}

const servers = list("a", "b", "c", "d");

test("without an order, the servers stay as they come", () => {
  expect(shown(NO_ORDER, servers)).toBe("a b c d");
});

test("a new server goes after the ones that the user has ordered", () => {
  expect(shown(order(["d", "b"]), servers)).toBe("d b a c");
});

test("a server that is missing is not shown, and it goes back to its place when it returns", () => {
  const current = order(["d", "gone", "c"], group(1, "Fabric", ["b", "lost", "a"]));
  expect(shown(current, servers)).toBe("Fabric: b a | d c");
  const moved = moveServer(current, servers, "c", { group: 1, before: "a" });
  expect(shown(moved, list("a", "b", "c", "d", "gone", "lost"))).toBe(
    "Fabric: b lost c a | d gone",
  );
});

test("a new server with the name of a deleted one does not get its place", () => {
  const current = order(["d", "c"], group(1, "Fabric", ["b", "a"]));
  expect(shown(forgetServer(current, "b"), servers)).toBe("Fabric: a | d c b");
  expect(shown(forgetServer(current, "d"), servers)).toBe("Fabric: b a | c d");
});

test("a server that a damaged file has twice is shown once", () => {
  const current = order(["a", "a"], group(1, "Fabric", ["b", "a"]), group(2, "Paper", ["b"]));
  expect(shown(current, servers)).toBe("Fabric: b a | Paper:  | c d");
});

test("moves a server before another one, to the end, and between groups", () => {
  let current = moveServer(NO_ORDER, servers, "d", { group: null, before: "b" });
  expect(shown(current, servers)).toBe("a d b c");
  current = moveServer(current, servers, "a", { group: null, before: null });
  expect(shown(current, servers)).toBe("d b c a");
  current = addGroup(current, "Fabric");
  const { id } = current.groups[0];
  current = moveServer(current, servers, "b", { group: id, before: null });
  current = moveServer(current, servers, "a", { group: id, before: "b" });
  expect(shown(current, servers)).toBe("Fabric: a b | d c");
  current = moveServer(current, servers, "b", { group: null, before: "c" });
  expect(shown(current, servers)).toBe("Fabric: a | d b c");
});

test("no move loses a server", () => {
  const current = order(["a"], group(1, "Fabric", ["b"]));
  const places = [
    { group: 9, before: null },
    { group: 1, before: "x" },
    { group: null, before: "b" },
    { group: null, before: "a" },
  ];
  for (const place of places) {
    const moved = moveServer(current, servers, "a", place);
    expect(serversInOrder(moved, servers).map(({ path }) => path).sort()).toEqual([
      "a",
      "b",
      "c",
      "d",
    ]);
  }
});

test("each new group has its own identifier, also after one goes", () => {
  let current = addGroup(addGroup(NO_ORDER, "Fabric"), "Paper");
  current = removeGroup(current, servers, current.groups[0].id);
  current = addGroup(current, "Forge");
  expect(new Set(current.groups.map(({ id }) => id)).size).toBe(2);
  expect(current.groups.map(({ name }) => name)).toEqual(["Paper", "Forge"]);
});

test("the servers of a deleted group go to the end of the ones without a group", () => {
  const current = order([], group(1, "Fabric", ["b", "a"]), group(2, "Paper", ["c"]));
  expect(shown(removeGroup(current, servers, 1), servers)).toBe("Paper: c | d b a");
});

test("renames, closes and opens only that group", () => {
  const current = order([], group(1, "Fabric", ["b"]), group(2, "Paper", ["c"]));
  const { groups } = toggleGroup(renameGroup(current, 1, "Friends"), 2);
  expect(groups).toEqual([group(1, "Friends", ["b"]), group(2, "Paper", ["c"], true)]);
  expect(toggleGroup({ groups, loose: [] }, 2).groups[1].isClosed).toBe(false);
});

test("orders the groups", () => {
  const current = order([], group(1, "A", []), group(2, "B", []), group(3, "C", []));
  const names = (before: number | null, id: number) =>
    moveGroup(current, id, before).groups.map(({ name }) => name).join("");
  expect(names(1, 3)).toBe("CAB");
  expect(names(null, 1)).toBe("BCA");
  expect(names(2, 2)).toBe("ABC");
  // It is not there any more
  expect(names(1, 9)).toBe("ABC");
});

test("the servers without a group are the last ones on the home page", () => {
  const current = order(["d"], group(1, "Fabric", ["c"], true), group(2, "Paper", ["a"]));
  expect(serversInOrder(current, servers).map(({ path }) => path)).toEqual(["c", "a", "d", "b"]);
});

test("a step of the keyboard goes through the open groups and skips the closed ones", () => {
  const current = order(
    ["d"],
    group(1, "Fabric", ["a", "b"]),
    group(2, "Paper", ["x"], true),
    group(3, "Forge", ["c"]),
  );
  const all = list("a", "b", "c", "d", "x");
  /** Where the server is after each step. */
  function walk(path: string, by: 1 | -1) {
    const seen: string[] = [];
    for (let now = current; ; ) {
      const place = stepOfServer(arrange(now, all), path, by);
      if (!place) return seen;
      now = moveServer(now, all, path, place);
      seen.push(shown(now, all));
    }
  }
  expect(walk("a", 1)).toEqual([
    "Fabric: b a | Paper: x | Forge: c | d",
    "Fabric: b | Paper: x | Forge: a c | d",
    "Fabric: b | Paper: x | Forge: c a | d",
    "Fabric: b | Paper: x | Forge: c | a d",
    "Fabric: b | Paper: x | Forge: c | d a",
  ]);
  expect(walk("d", -1)).toEqual([
    "Fabric: a b | Paper: x | Forge: c d | ",
    "Fabric: a b | Paper: x | Forge: d c | ",
    "Fabric: a b d | Paper: x | Forge: c | ",
    "Fabric: a d b | Paper: x | Forge: c | ",
    "Fabric: d a b | Paper: x | Forge: c | ",
  ]);
});

test("a step of a group stops at both ends", () => {
  const { groups } = order([], group(1, "A", []), group(2, "B", []), group(3, "C", []));
  expect(stepOfGroup(groups, 1, -1)).toBeUndefined();
  expect(stepOfGroup(groups, 1, 1)).toBe(3);
  expect(stepOfGroup(groups, 2, 1)).toBeNull();
  expect(stepOfGroup(groups, 3, -1)).toBe(2);
  expect(stepOfGroup(groups, 3, 1)).toBeUndefined();
});

test("knows when a server would stay where it is", () => {
  const arranged = arrange(order(["c", "d"], group(1, "Fabric", ["a", "b"])), servers);
  expect(isSamePlace(arranged, "a", { group: 1, before: "a" })).toBe(true);
  expect(isSamePlace(arranged, "a", { group: 1, before: "b" })).toBe(true);
  expect(isSamePlace(arranged, "a", { group: 1, before: null })).toBe(false);
  expect(isSamePlace(arranged, "b", { group: 1, before: null })).toBe(true);
  expect(isSamePlace(arranged, "b", { group: null, before: null })).toBe(false);
  expect(isSamePlace(arranged, "d", { group: null, before: null })).toBe(true);
});
