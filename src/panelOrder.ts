import type { PanelGroup, PanelOrder, Server } from "./api";

export const NO_ORDER: PanelOrder = { groups: [], loose: [] };

/** A group with the servers that are there. */
export interface ServerGroup extends Omit<PanelGroup, "servers"> {
  servers: readonly Server[];
}

export interface Arranged {
  groups: readonly ServerGroup[];
  loose: readonly Server[];
}

/** Where a server goes. */
export interface Place {
  /** `null` is without a group. */
  group: number | null;
  /** The folder of the next server, or `null` to be the last one. */
  before: string | null;
}

/** What the panel shows. The servers that the user has not ordered go at the end, as they come. */
export function arrange(order: PanelOrder, servers: readonly Server[]): Arranged {
  const left = new Map(servers.map((server) => [server.path, server]));
  const take = (paths: readonly string[]) =>
    paths.flatMap((path) => {
      const server = left.get(path);
      left.delete(path);
      return server ? [server] : [];
    });
  const groups = order.groups.map((group) => ({ ...group, servers: take(group.servers) }));
  const loose = take(order.loose);
  return { groups, loose: [...loose, ...left.values()] };
}

/** All of them in one list, also the ones in a closed group. */
export function serversInOrder(order: PanelOrder, servers: readonly Server[]): Server[] {
  const { groups, loose } = arrange(order, servers);
  return [...groups.flatMap((group) => group.servers), ...loose];
}

/** The folders without a group, with the new ones that the user has not ordered. */
function allLoose({ groups, loose }: PanelOrder, servers: readonly Server[]) {
  const listed = new Set([...groups.flatMap((group) => group.servers), ...loose]);
  return [...loose, ...servers.map(({ path }) => path).filter((path) => !listed.has(path))];
}

/** Puts something before another one, or at the end. */
function put<T>(items: readonly T[], item: T, index: number): T[] {
  return index < 0 ? [...items, item] : [...items.slice(0, index), item, ...items.slice(index)];
}

export function moveServer(
  order: PanelOrder,
  servers: readonly Server[],
  path: string,
  { group, before }: Place,
): PanelOrder {
  if (before === path) return order;
  const change = (paths: readonly string[], id: number | null) => {
    const others = paths.filter((other) => other !== path);
    if (id !== group) return others;
    return put(others, path, before === null ? -1 : others.indexOf(before));
  };
  return {
    groups: order.groups.map((item) => ({ ...item, servers: change(item.servers, item.id) })),
    loose: change(allLoose(order, servers), null),
  };
}

/** The server does not exist any more. One that is only missing keeps its place. */
export function forgetServer(order: PanelOrder, path: string): PanelOrder {
  const others = (paths: readonly string[]) => paths.filter((other) => other !== path);
  const groups = order.groups.map((group) => ({ ...group, servers: others(group.servers) }));
  return { groups, loose: others(order.loose) };
}

/** Puts a group before another one, or at the end. */
export function moveGroup(order: PanelOrder, id: number, before: number | null): PanelOrder {
  const group = order.groups.find((item) => item.id === id);
  if (!group || before === id) return order;
  const others = order.groups.filter((item) => item !== group);
  const index = others.findIndex((item) => item.id === before);
  return { ...order, groups: put(others, group, index) };
}

/** The new group is the last one. */
export function addGroup(order: PanelOrder, name: string): PanelOrder {
  const id = Math.max(0, ...order.groups.map((group) => group.id)) + 1;
  return { ...order, groups: [...order.groups, { id, name, isClosed: false, servers: [] }] };
}

const changeGroup = (order: PanelOrder, id: number, change: (group: PanelGroup) => PanelGroup) => ({
  ...order,
  groups: order.groups.map((group) => (group.id === id ? change(group) : group)),
});

export const renameGroup = (order: PanelOrder, id: number, name: string): PanelOrder =>
  changeGroup(order, id, (group) => ({ ...group, name }));

export const toggleGroup = (order: PanelOrder, id: number): PanelOrder =>
  changeGroup(order, id, (group) => ({ ...group, isClosed: !group.isClosed }));

/** Its servers stay, without a group. */
export function removeGroup(order: PanelOrder, servers: readonly Server[], id: number): PanelOrder {
  const removed = order.groups.find((group) => group.id === id);
  return {
    groups: order.groups.filter((group) => group !== removed),
    loose: [...allLoose(order, servers), ...(removed?.servers ?? [])],
  };
}

/** The next place up or down, for the keyboard. A server that went into a closed group would
 * disappear, so it skips them. Without a place, it is already at the end. */
export function stepOfServer(
  { groups, loose }: Arranged,
  path: string,
  by: 1 | -1,
): Place | undefined {
  const lists = [
    ...groups.filter((group) => !group.isClosed),
    { id: null, servers: loose },
  ];
  const at = lists.findIndex(({ servers }) => servers.some((server) => server.path === path));
  if (at < 0) return undefined;
  const { id, servers } = lists[at];
  const index = servers.findIndex((server) => server.path === path);
  const next = lists[at + by];
  if (by < 0) {
    if (index > 0) return { group: id, before: servers[index - 1].path };
    return next && { group: next.id, before: null };
  }
  if (index < servers.length - 1) return { group: id, before: servers[index + 2]?.path ?? null };
  return next && { group: next.id, before: next.servers[0]?.path ?? null };
}

/** The group that goes after this one when it moves up or down, or `null` when it becomes the last
 * one. Without a value, it is already at the end. */
export function stepOfGroup(
  groups: readonly { id: number }[],
  id: number,
  by: 1 | -1,
): number | null | undefined {
  const index = groups.findIndex((group) => group.id === id);
  if (index < 0 || !groups[index + by]) return undefined;
  return groups[by < 0 ? index - 1 : index + 2]?.id ?? null;
}

/** Whether a server would stay where it is. */
export function isSamePlace({ groups, loose }: Arranged, path: string, place: Place): boolean {
  const servers =
    place.group === null ? loose : groups.find((group) => group.id === place.group)?.servers;
  const index = servers?.findIndex((server) => server.path === path) ?? -1;
  if (!servers || index < 0) return false;
  return place.before === path || place.before === (servers[index + 1]?.path ?? null);
}
