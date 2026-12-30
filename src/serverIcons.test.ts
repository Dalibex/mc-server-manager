import { expect, test, vi } from "vitest";
import * as api from "./api";
import { changeIcon, iconOf, iconsOf, loadIcons } from "./serverIcons";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./preferences", () => ({ changePreferences: vi.fn() }));

const server = (path: string, data: string | null = path) => ({ path, data }) as api.Server;
const bytes = (...list: number[]) => new Uint8Array(list).buffer;
const [ONE, TWO] = ["data:image/png;base64,AQ==", "data:image/png;base64,Ag=="];

test("one server without a readable picture does not affect the others", async () => {
  vi.spyOn(api, "serverIcon").mockImplementation(async ({ path }, place) => {
    if (path === "locked") throw "code:denied";
    if (path === "both") return place === "server" ? bytes(1) : bytes(2);
    return path === "world" && place === "world" ? bytes(2) : bytes();
  });
  const names = ["both", "world", "none", "locked"];
  const servers = [...names.map((name) => server(name)), server("volume", null)];
  await loadIcons(servers);
  expect(servers.map(iconOf)).toEqual([ONE, TWO, null, null, null]);
  expect(iconsOf(servers[0])).toEqual({ own: ONE, world: TWO });
});

test("shows the new picture at once, and the one of the world after the user removes it", async () => {
  vi.spyOn(api, "serverIcon").mockImplementation(async (_, place) => {
    await new Promise((resolve) => setTimeout(resolve, 5));
    return place === "world" ? bytes(2) : bytes();
  });
  vi.spyOn(api, "saveServerIcon").mockResolvedValue();
  const remove = vi.spyOn(api, "removeServerIcon").mockResolvedValue();
  const one = server("one");
  await loadIcons([one]);
  // A slow read from before the change does not bring the old picture back
  const slow = loadIcons([one]);
  await changeIcon(one, new Uint8Array([1]));
  await slow;
  expect(iconOf(one)).toBe(ONE);
  await changeIcon(one, null);
  expect(iconOf(one)).toBe(TWO);

  // An error leaves the picture as it was
  await changeIcon(one, new Uint8Array([1]));
  remove.mockRejectedValue("code:denied");
  await expect(changeIcon(one, null)).rejects.toBe("code:denied");
  expect(iconOf(one)).toBe(ONE);
});
