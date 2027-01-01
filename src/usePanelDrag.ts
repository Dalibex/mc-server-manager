import { computed, type Ref } from "vue";
import type { Server } from "./api";
import type { Arranged, Place } from "./panelOrder";
import {
  GAP,
  spotsForGroup,
  spotsForServer,
  staysThere,
  takerOf,
  type Moved,
  type Part,
  type Target,
} from "./panelSpots";
import { useListDrag } from "./useListDrag";

export type Dragged =
  | { kind: "server"; server: Server }
  | { kind: "group"; group: { id: number; name: string } };

const LINE = 3;

const movedOf = (item: Dragged): Moved =>
  item.kind === "server"
    ? { kind: "server", path: item.server.path }
    : { kind: "group", id: item.group.id };

/** The part of the list with a group, or with the servers that have none. */
export const partOf = (area: HTMLElement | null, group: number | null) =>
  area?.querySelector<HTMLElement>(`[data-group="${group ?? "none"}"]`) ?? null;

/** Moves servers and groups of the side panel with the pointer. The list says in `data-group` and
 * `data-path` where each thing is. */
export function usePanelDrag({
  area,
  arranged,
  moveServer,
  moveGroup,
}: {
  area: Readonly<Ref<HTMLElement | null>>;
  arranged: Readonly<Ref<Arranged>>;
  moveServer: (server: Server, place: Place) => void;
  moveGroup: (group: number, before: number | null) => void;
}) {
  /** What is on the screen now. */
  const parts = (): Part[] =>
    [...arranged.value.groups.map(({ id }) => id), null].flatMap((group) => {
      const part = partOf(area.value, group);
      if (!part) return [];
      const { top, bottom } = part.getBoundingClientRect();
      const rows = [...part.querySelectorAll<HTMLElement>("[data-path]")].map((row) => {
        const { top, bottom } = row.getBoundingClientRect();
        return { path: row.dataset.path ?? "", top, bottom };
      });
      return [{ group, top, bottom, rows }];
    });

  const { item, spot, pointer, grab } = useListDrag<Dragged, Target>({
    area,
    spotsOf: ({ kind }) => (kind === "server" ? spotsForServer : spotsForGroup)(parts()),
    drop(dropped, target) {
      if (dropped.kind === "server") {
        if (target.kind === "server") moveServer(dropped.server, target.place);
      } else if (target.kind === "group") moveGroup(dropped.group.id, target.before);
    },
  });

  const taker = computed(() => takerOf(arranged.value, spot.value?.target));

  /** The line where it falls, in the window. It is not there if nothing would change. */
  const line = computed(() => {
    const list = area.value?.getBoundingClientRect();
    if (!list || !spot.value || !item.value || taker.value !== undefined) return null;
    const { y, target } = spot.value;
    const isInSight = y >= list.top - GAP && y <= list.bottom + GAP;
    if (!isInSight || staysThere(arranged.value, movedOf(item.value), target)) return null;
    return {
      top: `${y - LINE / 2}px`,
      left: `${list.left}px`,
      width: `${list.width}px`,
      height: `${LINE}px`,
    };
  });

  return { dragged: item, pointer, grab, taker, line };
}
