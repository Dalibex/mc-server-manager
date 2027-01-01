import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import * as api from "./api";
import en from "./locales/en.json";
import es from "./locales/es.json";
import { ACCESS_TEXTS, addPortText, OUTSIDE_TEXTS, REACH_TEXTS, useInvite } from "./useInvite";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("vue-i18n", () => ({ useI18n: () => ({ t: (key: string) => key }) }));

const found: api.Invitation = {
  homes: [
    {
      name: "Ethernet",
      address: "192.168.1.20:25570",
      computer: "192.168.1.20",
      router: "192.168.1.1",
    },
  ],
  hamachi: null,
  vpn: false,
  port: 25570,
  reach: "everyone",
  only: null,
};
const answers: api.Outside = { result: "answers", address: "203.0.113.7:25570", ipv6: false };
beforeEach(() => {
  vi.spyOn(api, "invitation").mockResolvedValue(found);
  vi.spyOn(api, "gameOptions").mockResolvedValue({ "white-list": "true", "online-mode": "true" });
  vi.spyOn(api, "checkFromOutside").mockResolvedValue(answers);
});
afterEach(() => void vi.restoreAllMocks());

const settle = () => new Promise((resolve) => setTimeout(resolve));

async function open(first?: api.ServerState["state"], data: string | null = "folder") {
  const server = shallowRef({ path: "one", data, port: 25570 } as api.Server);
  const stateOf = (state: string, port = 25570) => ({ state, port }) as api.ServerState;
  const state = shallowRef(first && stateOf(first));
  const page = effectScope().run(() => useInvite(() => server.value, () => state.value))!;
  await settle();
  const changeState = async (name: string, port?: number) => {
    state.value = stateOf(name, port);
    await nextTick();
  };
  return { ...page, changeState, server };
}

test("asks the internet only when the user presses the button", async () => {
  const { step, publicAddress, hasResult, check, changeState } = await open("running");
  await changeState("starting");
  await changeState("running");
  await settle();
  expect(api.checkFromOutside).not.toHaveBeenCalled();
  expect([step.value, publicAddress.value, hasResult.value]).toEqual(["ask", null, false]);

  const checking = check();
  expect(step.value).toBe("checking");
  // The user presses the button twice
  void check();
  await checking;
  expect(api.checkFromOutside).toHaveBeenCalledTimes(1);
  expect([step.value, publicAddress.value]).toEqual(["answers", "203.0.113.7:25570"]);
});

test("each result has its own text", async () => {
  const { step, publicAddress, hasResult, canCheck, check } = await open("running");
  for (const [result, address] of [
    ["another", "203.0.113.7"],
    ["unsure", "203.0.113.7"],
    ["silent", "203.0.113.7"],
    ["hidden", null],
    ["unchecked", "203.0.113.7"],
    ["unchecked", null],
    ["noInternet", null],
  ] as const) {
    vi.mocked(api.checkFromOutside).mockResolvedValue({ result, address, ipv6: false });
    await check();
    expect([step.value, publicAddress.value]).toEqual([result, address]);
    expect([hasResult.value, canCheck.value]).toEqual([true, true]);
  }
});

test("an address of IPv6 does not lead to the router", async () => {
  const { step, isIpv6, check } = await open("running");
  await check();
  expect(isIpv6.value).toBe(false);
  const address = "[2001:db8::7]:25570";
  vi.mocked(api.checkFromOutside).mockResolvedValue({ result: "silent", address, ipv6: true });
  await check();
  expect([step.value, isIpv6.value]).toEqual(["silentIpv6", true]);
  expect(es.invite.outside.silentIpv6).not.toContain("router");
  expect(en.invite.outside.silentIpv6).not.toContain("router");
});

test("does not send the user to something that is not on the page", async () => {
  for (const [reach, ipv6, expected] of [
    ["everyone", false, "silent"],
    ["home", false, "silentRouter"],
    ["home", true, "silentOnly"],
    ["outside", false, "silentFirewall"],
    ["outside", true, "silentOnly"],
  ] as const) {
    vi.mocked(api.invitation).mockResolvedValue({ ...found, reach });
    const address = "203.0.113.7:25570";
    vi.mocked(api.checkFromOutside).mockResolvedValue({ result: "silent", address, ipv6 });
    const { step, shown, check } = await open("running");
    await check();
    expect(step.value).toBe(expected);
    for (const texts of [en, es]) {
      const text = String(textOf(texts, OUTSIDE_TEXTS[step.value]));
      if (!shown.value.includes("hamachi")) expect(text).not.toContain("Hamachi");
      if (!shown.value.includes("router")) expect(text).not.toContain("router");
    }
  }
  // The page adds the advice to these only when it explains Hamachi
  for (const { outside, router, hamachi } of [en.invite, es.invite]) {
    const texts = [outside.ipv6, router.ipv6, router.sharedAddress];
    expect(texts.filter((text) => text.includes("Hamachi"))).toEqual([]);
    expect([hamachi.better, hamachi.instead].every((text) => text.includes("Hamachi"))).toBe(true);
  }
});

test("says that the answer can be an old one", async () => {
  const { canBeOld, check } = await open("running");
  for (const [result, expected] of [
    ["silent", true],
    ["another", true],
    ["unsure", true],
    ["answers", false],
    ["hidden", false],
    ["noInternet", false],
  ] as const) {
    vi.mocked(api.checkFromOutside).mockResolvedValue({ result, address: null, ipv6: false });
    const checking = check();
    expect(canBeOld.value).toBe(false);
    await checking;
    expect(canBeOld.value, result).toBe(expected);
  }
});

test("says why a server that is not running has no check", async () => {
  for (const [state, expected] of [
    [undefined, "loading"],
    ["starting", "wait"],
    ["stopping", "stopping"],
    ["stopped", "closed"],
    ["unknown", "unknown"],
  ] as const) {
    const { step, canCheck, check } = await open(state);
    expect([step.value, canCheck.value]).toEqual([expected, false]);
    await check();
  }
  expect(api.checkFromOutside).not.toHaveBeenCalled();
});

test("forgets the result when the server closes, also if it arrives later", async () => {
  const { step, publicAddress, check, changeState } = await open("running");
  await check();
  await changeState("stopped");
  expect([step.value, publicAddress.value]).toEqual(["closed", null]);
  await changeState("running");
  await settle();
  expect(step.value).toBe("ask");

  let answer = (_: api.Outside) => {};
  vi.mocked(api.checkFromOutside).mockReturnValue(new Promise((resolve) => (answer = resolve)));
  const checking = check();
  await changeState("stopped");
  expect(step.value).toBe("closed");
  await changeState("running");
  answer(answers);
  await checking;
  expect([step.value, publicAddress.value]).toEqual(["ask", null]);
});

test("an error of the app is not a result", async () => {
  vi.mocked(api.checkFromOutside).mockRejectedValueOnce("code:closed");
  const { step, failure, check } = await open("running");
  await check();
  expect([step.value, failure.value]).toEqual(["ask", "errors.closed"]);
  await check();
  expect([step.value, failure.value]).toEqual(["answers", null]);
});

test("does not check a server without a known port", async () => {
  vi.mocked(api.invitation).mockResolvedValue({ ...found, port: null });
  const { step, canCheck } = await open("running");
  expect([step.value, canCheck.value]).toEqual(["noPort", false]);
});

test("reads the addresses again when the server or its port change", async () => {
  const { addresses, server, changeState } = await open("stopped");
  expect(addresses.value).toEqual(found);
  const { invitation } = vi.mocked(api);
  invitation.mockClear();
  for (const change of [
    () => changeState("running"),
    () => changeState("running", 25571),
    // The user changed an option, and the app looked at the files again
    () => void (server.value = { ...server.value, port: 25572 }),
  ]) {
    const other = { ...found, port: 25571 + invitation.mock.calls.length };
    invitation.mockResolvedValueOnce(other);
    await change();
    await settle();
    expect(addresses.value).toEqual(other);
  }
  expect(invitation).toHaveBeenCalledTimes(3);
  await changeState("running", 25571);
  expect(invitation).toHaveBeenCalledTimes(3);
});

test("shows each thing when it arrives, and says that it waits for the others", async () => {
  let answerOptions = (_: api.GameOptions) => {};
  const slowOptions = new Promise<api.GameOptions>((resolve) => (answerOptions = resolve));
  vi.mocked(api.gameOptions).mockReturnValueOnce(slowOptions);
  const { addresses, isLoading, access, allowsFalseNames } = await open("stopped");
  expect([addresses.value, isLoading.value]).toEqual([found, false]);
  expect([access.value, allowsFalseNames.value]).toEqual(["loading", false]);
  answerOptions({ "white-list": "false" });
  await settle();
  expect(access.value).toBe("off");

  let answer = (_: api.Invitation) => {};
  const slow = new Promise<api.Invitation>((resolve) => (answer = resolve));
  vi.mocked(api.invitation).mockReturnValueOnce(slow);
  const page = await open("running");
  expect([page.isLoading.value, page.step.value, page.access.value]).toEqual([
    true,
    "loading",
    "on",
  ]);
  answer(found);
  await settle();
  expect([page.isLoading.value, page.step.value]).toEqual([false, "ask"]);
});

test("a slow reading does not hide a newer one", async () => {
  let answer = (_: api.Invitation) => {};
  const slow = new Promise<api.Invitation>((resolve) => (answer = resolve));
  vi.mocked(api.invitation).mockReturnValueOnce(slow);
  const { addresses, read } = await open("running");
  await read();
  answer({ ...found, port: 1 });
  await settle();
  expect(addresses.value).toEqual(found);
});

test("says why it could not read the addresses", async () => {
  vi.mocked(api.invitation).mockRejectedValueOnce("code:notFound");
  const { error, addresses, isLoading, read } = await open("running");
  expect([error.value, addresses.value]).toEqual(["errors.notFound", null]);
  expect(isLoading.value).toBe(false);
  await read();
  expect([error.value, addresses.value]).toEqual([null, found]);
});

test("shows only what can work with the address where the server listens", async () => {
  for (const [reach, expected] of [
    ["everyone", ["home", "outside", "hamachi", "router"]],
    ["unknown", ["home", "outside", "hamachi", "router"]],
    ["home", ["home", "outside", "router"]],
    ["hamachi", ["hamachi"]],
    ["outside", ["outside"]],
    ["onlyHere", []],
    ["other", []],
  ] as const) {
    vi.mocked(api.invitation).mockResolvedValue({ ...found, reach });
    const { shown, reachText, canCheck, check } = await open("running");
    expect(shown.value).toEqual(expected);
    expect(reachText.value === null).toBe(reach === "everyone");
    const canBeAsked = (expected as readonly string[]).includes("outside");
    expect(canCheck.value).toBe(canBeAsked);
    vi.mocked(api.checkFromOutside).mockClear();
    await check();
    expect(api.checkFromOutside).toHaveBeenCalledTimes(canBeAsked ? 1 : 0);
  }
});

test("reads the options as the game does", async () => {
  for (const [options, access, isOpen] of [
    [{ "white-list": "true", "online-mode": "true" }, "on", false],
    [{ "white-list": "TRUE", "online-mode": "True" }, "on", false],
    [{ "white-list": "false", "online-mode": "true" }, "off", false],
    [{ "white-list": "true", "online-mode": "false" }, "on", true],
    [{ "white-list": "FALSE", "online-mode": "FALSE" }, "off", true],
    // For the game, only the word alone is true
    [{ "white-list": "true ", "online-mode": "true " }, "off", true],
    [{ "white-list": "yes", "online-mode": "" }, "off", true],
    // It adds the ones that are missing: without a whitelist, and with a check of the accounts
    [{ motd: "Hi" }, "off", false],
    // The server has not created its file yet
    [{}, "unknown", false],
  ] as const) {
    vi.mocked(api.gameOptions).mockResolvedValue(options);
    const page = await open("stopped");
    expect([page.access.value, page.allowsFalseNames.value], JSON.stringify(options)).toEqual([
      access,
      isOpen,
    ]);
  }
});

test("a volume of Docker hides the whitelist and the check of the accounts", async () => {
  vi.mocked(api.gameOptions).mockRejectedValueOnce("code:notFound");
  expect((await open("stopped")).access.value).toBe("unknown");
  vi.mocked(api.gameOptions).mockClear();
  expect((await open("stopped", null)).access.value).toBe("unknown");
  expect(api.gameOptions).not.toHaveBeenCalled();
  expect(es.invite.access.unknown).toMatch(/whitelist.*cuentas/);
  expect(en.invite.access.unknown).toMatch(/whitelist.*accounts/);
});

test("the address of Hamachi needs the port unless it is the usual one", async () => {
  const text = async (changes: Partial<api.Invitation>) => {
    vi.mocked(api.invitation).mockResolvedValue({ ...found, ...changes });
    return (await open("stopped")).hamachiText.value;
  };
  expect(await text({})).toBe("invite.hamachi.addressAndPort");
  expect(await text({ port: 25565 })).toBe("invite.hamachi.address");
  expect(await text({ port: null })).toBe("invite.hamachi.address");
  expect(await text({ hamachi: "25.10.20.30:25570" })).toBe("invite.hamachi.yours");
});

test("the step of the router keeps what the app knows", () => {
  const texts = [
    addPortText(25570, "192.168.1.20"),
    addPortText(25570, undefined),
    addPortText(null, "192.168.1.20"),
    addPortText(undefined, undefined),
  ];
  const has = (key: string) => {
    const text = String(textOf(es, key));
    return [text.includes("{port}"), text.includes("{computer}")];
  };
  expect(texts.map(has)).toEqual([
    [true, true],
    [true, false],
    [false, true],
    [false, false],
  ]);
});

const textOf = (texts: object, key: string) =>
  key.split(".").reduce<unknown>((part, name) => Object(part)[name], texts);

test("every state has its own text in both languages", () => {
  for (const texts of [en, es]) {
    for (const keys of [OUTSIDE_TEXTS, ACCESS_TEXTS, REACH_TEXTS]) {
      const all = Object.values(keys).map((key) => textOf(texts, key));
      expect(all.every((text) => typeof text === "string" && text)).toBe(true);
      expect(new Set(all).size).toBe(all.length);
    }
    // What nobody knows must not sound like a server that nobody can reach
    for (const key of [
      OUTSIDE_TEXTS.unchecked,
      OUTSIDE_TEXTS.noInternet,
      OUTSIDE_TEXTS.unknown,
    ]) {
      expect(textOf(texts, key)).toMatch(/does not know|no sabe/);
    }
    // The user reads who receives the address before pressing the button
    expect(textOf(texts, OUTSIDE_TEXTS.ask)).toMatch(/Cloudflare.*mcstatus\.io/);
  }
});
