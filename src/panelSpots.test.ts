import { expect, test } from "vitest";
import type { Server } from "./api";
import { arrange } from "./panelOrder";
import { spotsForGroup, spotsForServer, staysThere, takerOf, type Part } from "./panelSpots";
import { nearest } from "./useListDrag";

const servers = ["a", "b", "c", "d"].map((path) => ({ path }) as Server);
const arranged = arrange(
  {
    groups: [
      { id: 1, name: "Open", isClosed: false, servers: ["a", "b"] },
      { id: 2, name: "Closed", isClosed: true, servers: ["c"] },
      { id: 3, name: "Empty", isClosed: false, servers: [] },
    ],
    loose: ["d"],
  },
  servers,
);
const row = (path: string, top: number) => ({ path, top, bottom: top + 50 });
/** The same groups on the screen: each name is 40 high. */
const parts: Part[] = [
  { group: 1, top: 0, bottom: 144, rows: [row("a", 40), row("b", 94)] },
  { group: 2, top: 148, bottom: 188, rows: [] },
  { group: 3, top: 192, bottom: 260, rows: [] },
  { group: null, top: 264, bottom: 354, rows: [row("d", 304)] },
];
const serverAt = (y: number) => nearest(spotsForServer(parts), y)?.target;
const groupAt = (y: number) => nearest(spotsForGroup(parts), y)?.target;
const place = (group: number | null, before: string | null) => ({
  kind: "server" as const,
  place: { group, before },
});

test("a server falls before the nearest one, or at the end of its group", () => {
  expect(serverAt(-50)).toEqual(place(1, "a"));
  expect(serverAt(90)).toEqual(place(1, "b"));
  expect(serverAt(140)).toEqual(place(1, null));
  expect(serverAt(300)).toEqual(place(null, "d"));
  expect(serverAt(900)).toEqual(place(null, null));
});

test("a server falls on the name of a group that shows none, and the group says that it takes it", () => {
  for (const [y, group] of [
    [168, 2],
    [226, 3],
  ]) {
    expect(serverAt(y)).toEqual(place(group, null));
    expect(takerOf(arranged, serverAt(y))).toBe(group);
  }
  expect(takerOf(arranged, serverAt(90))).toBeUndefined();
  expect(takerOf(arranged, undefined)).toBeUndefined();
  expect(takerOf({ groups: [], loose: [] }, place(null, null))).toBeNull();
});

test("a group falls between the others, and never after the servers without a group", () => {
  expect(groupAt(0)).toEqual({ kind: "group", before: 1 });
  expect(groupAt(150)).toEqual({ kind: "group", before: 2 });
  expect(groupAt(900)).toEqual({ kind: "group", before: null });
  expect(spotsForGroup(parts.slice(3))).toEqual([]);
});

test("knows when nothing would change", () => {
  const stays = (id: number, before: number | null) =>
    staysThere(arranged, { kind: "group", id }, { kind: "group", before });
  expect([stays(1, 1), stays(1, 2), stays(1, 3), stays(1, null)]).toEqual([true, true, false, false]);
  expect([stays(3, null), stays(3, 2)]).toEqual([true, false]);
  const server = { kind: "server", path: "a" } as const;
  expect(staysThere(arranged, server, place(1, "b"))).toBe(true);
  expect(staysThere(arranged, server, place(2, null))).toBe(false);
});
