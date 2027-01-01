import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { createSSRApp, effectScope } from "vue";
import { renderToString } from "vue/server-renderer";
import * as api from "./api";
import ServerInvite from "./components/ServerInvite.vue";
import { i18n } from "./i18n";

vi.hoisted(() => vi.stubGlobal("localStorage", { getItem: () => null }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./errors", () => ({ useErrorText: () => String }));
type Page = ReturnType<typeof import("./useInvite").useInvite>;
/** The page draws only once here, so it takes what the app has already read. */
const ready = vi.hoisted(() => ({ page: null as unknown }));
vi.mock("./useInvite", async (load) => ({
  ...(await load<object>()),
  useInvite: () => ready.page,
}));

const found: api.Invitation = {
  homes: [
    { name: "Ethernet", address: "192.168.1.20", computer: "192.168.1.20", router: "192.168.1.1" },
  ],
  hamachi: null,
  vpn: false,
  port: 25565,
  reach: "everyone",
  only: null,
};
const SAFE = { "white-list": "true", "online-mode": "true" };
const HOME = "Same network";
const HAMACHI = "Open the Hamachi website";
const ROUTER = "Opening the port in the router";
const INTERNET = "Over the internet";

beforeEach(() => {
  i18n.global.locale.value = "en";
  vi.stubGlobal("window", { addEventListener() {}, removeEventListener() {} });
});
afterEach(() => void vi.restoreAllMocks());

/** What a person reads in the tab. */
async function read({
  addresses = {},
  options = SAFE,
  outside,
  runtime = "native",
}: {
  addresses?: Partial<api.Invitation>;
  options?: api.GameOptions | null;
  outside?: api.Outside;
  runtime?: api.Server["runtime"];
}) {
  const server = { path: "/one", data: options && "/one", port: 25565, runtime } as api.Server;
  const state = { state: "running", port: 25565 } as api.ServerState;
  vi.spyOn(api, "invitation").mockResolvedValue({ ...found, ...addresses });
  vi.spyOn(api, "gameOptions").mockResolvedValue(options ?? {});
  const { useInvite } = await vi.importActual<typeof import("./useInvite")>("./useInvite");
  const page: Page = effectScope().run(() => useInvite(() => server, () => state))!;
  await new Promise((resolve) => setTimeout(resolve));
  if (outside) {
    vi.spyOn(api, "checkFromOutside").mockResolvedValue(outside);
    await page.check();
  }
  ready.page = page;
  const html = await renderToString(createSSRApp(ServerInvite, { server, state }).use(i18n));
  return html
    .replace(/<!--.*?-->/g, "")
    .replace(/<[^>]+>/g, " ")
    .replace(/\s+/g, " ");
}
const cardsOf = (text: string) =>
  [HOME, HAMACHI, ROUTER, INTERNET].filter((title) => text.includes(title));

test("each way to play has a card, and only the ones that can work", async () => {
  for (const [reach, cards] of [
    ["everyone", [HOME, HAMACHI, ROUTER]],
    ["unknown", [HOME, HAMACHI, ROUTER]],
    ["home", [HOME, ROUTER]],
    ["hamachi", [HAMACHI]],
    ["outside", [INTERNET]],
    ["onlyHere", []],
    ["other", []],
  ] as const) {
    expect(cardsOf(await read({ addresses: { reach, only: "10.0.0.5" } })), reach).toEqual(cards);
  }
});

test("says how to accept players at every address, and not that nobody comes from outside", async () => {
  for (const reach of ["home", "hamachi", "outside", "other", "onlyHere", "unknown"] as const) {
    const addresses = { reach, only: "10.0.0.5" };
    expect(await read({ addresses }), reach).toContain("at every address, stop it and empty");
    const docker = await read({ addresses, runtime: "docker" });
    expect(docker, reach).toMatch(/at every address, .* Compose file/);
  }
  expect(await read({})).not.toContain("at every address");
});

test("the steps of the router disappear with an address of IPv6", async () => {
  const address = "[2001:db8::7]";
  const text = await read({ outside: { result: "answers", address, ipv6: true } });
  expect(cardsOf(text)).toEqual([HOME, HAMACHI, INTERNET]);
  expect(text).not.toContain("Open your router");
  expect(text).toContain(address);
  expect(text).toContain("It is IPv6");
});

test("the router gets the address of this computer in the home", async () => {
  const text = await read({ addresses: { port: 25570 } });
  expect(text).toMatch(/Open your router in the browser: 192\.168\.1\.1 /);
  expect(text).toContain("Open the port 25570 TCP to this computer: 192.168.1.20");
  const unknown = await read({ addresses: { homes: [] } });
  expect(unknown).toContain("It is usually 192.168.1.1.");
  expect(unknown).toContain("Open the port 25565 TCP to this computer.");
});

test("the address of Hamachi takes the place of the link", async () => {
  expect(await read({})).toContain("Open the Hamachi website");
  const text = await read({ addresses: { hamachi: "25.10.20.30" } });
  expect(text).toContain("25.10.20.30");
  expect(text).not.toContain("Open the Hamachi website");
});

test("warns of a danger where anybody could reach the server, with the tab that changes it", async () => {
  const ACCESS = "Go to Access";
  const SETTINGS = "Go to Settings";
  const buttons = (text: string) => [ACCESS, SETTINGS].filter((button) => text.includes(button));
  const noWhitelist = { ...SAFE, "white-list": "false" };
  const falseNames = { ...SAFE, "online-mode": "false" };

  expect(buttons(await read({}))).toEqual([]);
  expect(buttons(await read({ options: noWhitelist }))).toEqual([ACCESS]);
  expect(buttons(await read({ options: falseNames }))).toEqual([SETTINGS]);
  const both = { "white-list": "false", "online-mode": "false" };
  expect(buttons(await read({ options: both }))).toEqual([ACCESS]);
  // The app cannot read the volume of Docker, so no tab of the app helps
  const hidden = await read({ options: null });
  expect(hidden).toContain("cannot read whether the whitelist is on");
  expect(buttons(hidden)).toEqual([]);

  for (const [reach, isWarned] of [
    ["home", true],
    ["outside", true],
    // The app does not know who can reach it
    ["other", true],
    ["hamachi", false],
    ["onlyHere", false],
  ] as const) {
    const text = await read({ addresses: { reach, only: "10.0.0.5" }, options: noWhitelist });
    expect(text.includes("Without a whitelist"), reach).toBe(isWarned);
  }
});
