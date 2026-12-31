import { shallowRef } from "vue";
import { removeServerBanner, saveServerBanner, serverBanner, type Server } from "./api";
import { BANNER } from "./crop";
import { loadViews, shareViews, viewImage } from "./gameViews";
import { lightImage } from "./picture";

/** Addresses of images. */
interface Banners {
  /** The one that the user chose. */
  own: string | null;
  /** A landscape of the game, until the user chooses. */
  usual: string | null;
}

const NONE: Banners = { own: null, usual: null };
const all = shallowRef<ReadonlyMap<string, Banners>>(new Map());
/** How many times the user has changed the banner of each server. */
const changes = new Map<string, number>();

const bannersOf = (server: Server) => all.value.get(server.path) ?? NONE;
export const hasOwnBanner = (server: Server) => bannersOf(server).own !== null;
/** What the server shows without the choice of the user. */
export const usualBannerOf = (server: Server) => bannersOf(server).usual;
export const bannerOf = (server: Server) => bannersOf(server).own ?? usualBannerOf(server);

const put = (server: Server, banners: Partial<Banners>) =>
  (all.value = new Map(all.value).set(server.path, { ...bannersOf(server), ...banners }));

async function loadOwn(server: Server) {
  const before = changes.get(server.path);
  // One that cannot be read is not worth an error: there is always the usual one
  const own = await serverBanner(server)
    .then((bytes) => (bytes.byteLength ? lightImage(bytes, BANNER) : null))
    .catch(() => null);
  // The user can have chosen another one in the meantime
  if (changes.get(server.path) === before) put(server, { own });
}

export async function loadBanners(servers: readonly Server[]) {
  const loading = servers.map(loadOwn);
  const views = shareViews(
    servers.map(({ path }) => path),
    await loadViews(),
  );
  const usual = servers.map(async (server) => {
    const view = views.get(server.path);
    put(server, { usual: view === undefined ? null : await viewImage(view) });
  });
  await Promise.all([...loading, ...usual]);
}

export async function changeBanner(server: Server, banner: Uint8Array<ArrayBuffer> | null) {
  const own = banner && (await lightImage(banner, BANNER));
  await (banner ? saveServerBanner(server, banner) : removeServerBanner(server));
  changes.set(server.path, (changes.get(server.path) ?? 0) + 1);
  put(server, { own });
}
