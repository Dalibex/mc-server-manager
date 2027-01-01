import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import * as api from "./api";
import en from "./locales/en.json";
import es from "./locales/es.json";
import { LANGUAGES } from "./languages";
import { addPortText, DANGER_TEXTS, OUTSIDE_TEXTS, REACH_TEXTS, useInvite } from "./useInvite";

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
    for (const { texts } of Object.values(LANGUAGES)) {
      const text = String(textOf(texts, OUTSIDE_TEXTS[step.value]));
      if (!shown.value.includes("hamachi")) expect(text).not.toContain("Hamachi");
      if (!shown.value.includes("router")) expect(text).not.toContain("router");
    }
  }
  // It can be there also without Hamachi
  for (const { outside } of [en.invite, es.invite]) expect(outside.ipv6).not.toContain("Hamachi");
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
  const { addresses, isLoading, dangers } = await open("stopped");
  expect([addresses.value, isLoading.value]).toEqual([found, false]);
  expect(dangers.value).toEqual([]);
  answerOptions({ "white-list": "false" });
  await settle();
  expect(dangers.value).toEqual(["noWhitelist"]);

  let answer = (_: api.Invitation) => {};
  const slow = new Promise<api.Invitation>((resolve) => (answer = resolve));
  vi.mocked(api.invitation).mockReturnValueOnce(slow);
  const page = await open("running");
  expect([page.isLoading.value, page.step.value]).toEqual([true, "loading"]);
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
  for (const [options, expected] of [
    [{ "white-list": "true", "online-mode": "true" }, []],
    [{ "white-list": "TRUE", "online-mode": "True" }, []],
    [{ "white-list": "false", "online-mode": "true" }, ["noWhitelist"]],
    [{ "white-list": "true", "online-mode": "false" }, ["falseNames"]],
    [{ "white-list": "FALSE", "online-mode": "FALSE" }, ["noWhitelist", "falseNames"]],
    // For the game, only the word alone is true
    [{ "white-list": "true ", "online-mode": "true " }, ["noWhitelist", "falseNames"]],
    [{ "white-list": "yes", "online-mode": "" }, ["noWhitelist", "falseNames"]],
    // It adds the ones that are missing: without a whitelist, and with a check of the accounts
    [{ motd: "Hi" }, ["noWhitelist"]],
    // The server has not created its file yet
    [{}, ["unknown"]],
  ] as const) {
    vi.mocked(api.gameOptions).mockResolvedValue(options);
    const { dangers } = await open("stopped");
    expect(dangers.value, JSON.stringify(options)).toEqual(expected);
  }
});

test("a volume of Docker hides the whitelist and the check of the accounts", async () => {
  vi.mocked(api.gameOptions).mockRejectedValueOnce("code:notFound");
  expect((await open("stopped")).dangers.value).toEqual(["unknown"]);
  vi.mocked(api.gameOptions).mockClear();
  expect((await open("stopped", null)).dangers.value).toEqual(["unknown"]);
  expect(api.gameOptions).not.toHaveBeenCalled();
  expect(es.invite.access.unknown).toMatch(/whitelist.*cuentas/);
  expect(en.invite.access.unknown).toMatch(/whitelist.*accounts/);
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

test("every state has its own text in every language", () => {
  for (const { texts } of Object.values(LANGUAGES)) {
    for (const keys of [OUTSIDE_TEXTS, DANGER_TEXTS, REACH_TEXTS]) {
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
