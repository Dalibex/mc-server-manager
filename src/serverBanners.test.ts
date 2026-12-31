import { beforeEach, expect, test, vi } from "vitest";
import * as api from "./api";
import { bannerOf, changeBanner, hasOwnBanner, loadBanners, usualBannerOf } from "./serverBanners";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
// The page draws the images, and here there is no page
vi.mock("./picture", () => ({
  lightImage: async (bytes: ArrayBuffer | Uint8Array<ArrayBuffer>) => {
    const [first] = new Uint8Array(bytes);
    if (first === 0) throw new Error("not an image");
    return `image ${first}`;
  },
}));

const server = (path: string) => ({ path }) as api.Server;
const bytes = (...list: number[]) => new Uint8Array(list).buffer;

beforeEach(() => {
  vi.spyOn(api, "gameViews").mockResolvedValue(["view"]);
  vi.spyOn(api, "gameView").mockResolvedValue(bytes(9));
});

test("a server without a banner that can be read shows a landscape of the game", async () => {
  vi.spyOn(api, "serverBanner").mockImplementation(async ({ path }) => {
    if (path === "locked") throw "code:denied";
    return path === "own" ? bytes(1) : path === "damaged" ? bytes(0) : bytes();
  });
  const servers = ["own", "none", "locked", "damaged"].map(server);
  await loadBanners(servers);
  expect(servers.map(bannerOf)).toEqual(["image 1", "image 9", "image 9", "image 9"]);
  expect(servers.map(hasOwnBanner)).toEqual([true, false, false, false]);
});

test("shows the new banner at once, and the landscape after the user removes it", async () => {
  vi.spyOn(api, "serverBanner").mockImplementation(async () => {
    await new Promise((resolve) => setTimeout(resolve, 5));
    return bytes();
  });
  const save = vi.spyOn(api, "saveServerBanner").mockResolvedValue();
  const remove = vi.spyOn(api, "removeServerBanner").mockResolvedValue();
  const one = server("one");
  await loadBanners([one]);
  // A slow read from before the change does not take the new one away
  const slow = loadBanners([one]);
  await changeBanner(one, new Uint8Array([2]));
  await slow;
  expect(bannerOf(one)).toBe("image 2");
  await changeBanner(one, null);
  expect(bannerOf(one)).toBe(usualBannerOf(one));

  // An error leaves the banner as it was
  await changeBanner(one, new Uint8Array([2]));
  remove.mockRejectedValue("code:denied");
  await expect(changeBanner(one, null)).rejects.toBe("code:denied");
  expect(bannerOf(one)).toBe("image 2");
  save.mockClear();
  await expect(changeBanner(one, new Uint8Array([0]))).rejects.toThrow("not an image");
  expect(save).not.toHaveBeenCalled();
});
