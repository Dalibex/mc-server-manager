import { isSamePlace, type Arranged, type Place } from "./panelOrder";
import type { Spot } from "./useListDrag";

/** Something that the user moves in the side panel. */
export type Moved = { kind: "server"; path: string } | { kind: "group"; id: number };
export type Target = { kind: "server"; place: Place } | { kind: "group"; before: number | null };

interface Box {
  top: number;
  bottom: number;
}

/** A group on the screen, or the servers without one, with the rows that it shows. */
export interface Part extends Box {
  group: number | null;
  rows: readonly (Box & { path: string })[];
}

/** Between two rows. The line goes in the middle. */
export const GAP = 4;

/** Before each server that is there, at the end of its group, or on a group that shows none. */
export function spotsForServer(parts: readonly Part[]): Spot<Target>[] {
  return parts.flatMap(({ group, rows, top, bottom }) => {
    const spot = (y: number, before: string | null): Spot<Target> => ({
      y,
      target: { kind: "server", place: { group, before } },
    });
    if (!rows.length) return [spot((top + bottom) / 2, null)];
    return [
      ...rows.map((row) => spot(row.top - GAP / 2, row.path)),
      spot(rows[rows.length - 1].bottom + GAP / 2, null),
    ];
  });
}

/** Before each group, or after the last one. The servers without a group are always at the end. */
export function spotsForGroup(parts: readonly Part[]): Spot<Target>[] {
  const spot = (y: number, before: number | null): Spot<Target> => ({
    y,
    target: { kind: "group", before },
  });
  const groups = parts.filter(({ group }) => group !== null);
  return [
    ...groups.map(({ group, top }) => spot(top - GAP / 2, group)),
    ...groups.slice(-1).map(({ bottom }) => spot(bottom + GAP / 2, null)),
  ];
}

/** Whether nothing would change. */
export function staysThere(arranged: Arranged, moved: Moved, target: Target): boolean {
  if (moved.kind === "server") {
    return target.kind === "server" && isSamePlace(arranged, moved.path, target.place);
  }
  if (target.kind !== "group") return true;
  const index = arranged.groups.findIndex(({ id }) => id === moved.id);
  const next = arranged.groups[index + 1]?.id ?? null;
  return target.before === moved.id || target.before === next;
}

/** The group that shows no server and takes the one in the air: `null` is without a group. A line
 * would say nothing there. */
export function takerOf({ groups, loose }: Arranged, target: Target | undefined) {
  if (target?.kind !== "server") return undefined;
  const { group } = target.place;
  const found = groups.find(({ id }) => id === group);
  const showsNone = found ? found.isClosed || !found.servers.length : !loose.length;
  return showsNone ? group : undefined;
}
