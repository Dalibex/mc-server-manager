import { shallowRef } from "vue";
import { removeServerIcon, saveServerIcon, serverIcon, type Server } from "./api";
import { imageOf } from "./faces";

/** Addresses of images. The game shows the one of the world when the server has none. */
interface Icons {
  own: string | null;
  world: string | null;
}

const NONE: Icons = { own: null, world: null };
const all = shallowRef<ReadonlyMap<string, Icons>>(new Map());
/** How many times the user has changed the picture of each server. */
const changes = new Map<string, number>();

export const iconsOf = (server: Server) => all.value.get(server.path) ?? NONE;

/** What the game shows, or null for its own picture. */
export function iconOf(server: Server) {
  const { own, world } = iconsOf(server);
  return own ?? world;
}

const put = (server: Server, icons: Icons) =>
  (all.value = new Map(all.value).set(server.path, icons));

async function loadIcon(server: Server) {
  const before = changes.get(server.path);
  // A picture that cannot be read is not worth an error: the type of the server has one
  const read = (place: "server" | "world") =>
    server.data === null ? null : serverIcon(server, place).then(imageOf, () => null);
  const [own, world] = await Promise.all([read("server"), read("world")]);
  // The user can have chosen another one in the meantime
  if (changes.get(server.path) === before) put(server, { own, world });
}

export const loadIcons = (servers: readonly Server[]) => Promise.all(servers.map(loadIcon));

export async function changeIcon(server: Server, icon: Uint8Array | null) {
  await (icon ? saveServerIcon(server, icon) : removeServerIcon(server));
  changes.set(server.path, (changes.get(server.path) ?? 0) + 1);
  put(server, { ...iconsOf(server), own: icon && imageOf(icon.slice().buffer) });
}
