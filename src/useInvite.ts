import { computed, shallowRef, watch } from "vue";
import {
  checkFromOutside,
  gameOptions,
  invitation,
  type GameOptions,
  type Invitation,
  type Outside,
  type Server,
  type ServerState,
} from "./api";
import { useErrorText } from "./errors";
import { isTrue } from "./gameFields";

/** The game adds this port by itself. */
const USUAL_PORT = 25565;

/** What the page says about the server from outside. */
export const OUTSIDE_TEXTS = {
  loading: "invite.outside.loading",
  closed: "invite.outside.closed",
  wait: "wait",
  stopping: "invite.outside.stopping",
  unknown: "invite.outside.unknown",
  noPort: "invite.outside.noPort",
  ask: "invite.outside.ask",
  checking: "invite.outside.checking",
  answers: "invite.outside.answers",
  another: "invite.outside.another",
  unsure: "invite.outside.unsure",
  silent: "invite.outside.silent",
  // Without all the ways to make it work, because of the address where the server listens
  silentRouter: "invite.outside.silentRouter",
  silentFirewall: "invite.outside.silentFirewall",
  silentIpv6: "invite.outside.silentIpv6",
  silentOnly: "invite.outside.silentOnly",
  hidden: "invite.outside.hidden",
  unchecked: "invite.outside.unchecked",
  noInternet: "invite.outside.noInternet",
} as const satisfies Record<Outside["result"], string> & Record<string, string>;

/** Whether the whitelist is on. */
export const ACCESS_TEXTS = {
  loading: "invite.access.loading",
  on: "invite.access.on",
  off: "invite.access.off",
  unknown: "invite.access.unknown",
} as const;

/** Why the page does not show all the addresses. */
export const REACH_TEXTS = {
  onlyHere: "invite.reach.onlyHere",
  home: "invite.reach.home",
  hamachi: "invite.reach.hamachi",
  outside: "invite.reach.outside",
  other: "invite.reach.other",
  unknown: "invite.reach.unknown",
} as const satisfies Record<Exclude<Invitation["reach"], "everyone">, string>;

type Part = "home" | "outside" | "hamachi" | "router";
const ALL: readonly Part[] = ["home", "outside", "hamachi", "router"];
/** What can work with each address where the server listens. */
const PARTS: Record<Invitation["reach"], readonly Part[]> = {
  everyone: ALL,
  unknown: ALL,
  // A router sends its players to that address of this computer
  home: ["home", "outside", "router"],
  hamachi: ["hamachi"],
  outside: ["outside"],
  onlyHere: [],
  other: [],
};

/** The step to open the port in the router, with what the app knows. */
export function addPortText(port: number | null | undefined, computer: string | undefined) {
  if (port) return computer ? "invite.router.add" : "invite.router.addPort";
  return computer ? "invite.router.addComputer" : "invite.router.addUnknown";
}

/** What the user needs to invite friends to a server. It uses the internet only in `check`, and keeps
 * nothing. */
export function useInvite(server: () => Server, state: () => ServerState | undefined) {
  const errorText = useErrorText();
  const addresses = shallowRef<Invitation | null>(null);
  /** Why the app could not read the addresses. */
  const error = shallowRef<string | null>(null);
  const isLoading = computed(() => addresses.value === null && error.value === null);
  /** It is null if the app cannot read them. */
  const options = shallowRef<GameOptions | null>();

  /** Each answer goes to the page when it arrives, unless there is a newer question. */
  let lastReading = 0;
  async function read() {
    const own = ++lastReading;
    const asked = server();
    const readAddresses = async () => {
      try {
        const found = await invitation(asked);
        if (own !== lastReading) return;
        addresses.value = found;
        error.value = null;
      } catch (reason) {
        if (own === lastReading) error.value = errorText(reason);
      }
    };
    const readOptions = async () => {
      const found = asked.data === null ? null : await gameOptions(asked).catch(() => null);
      if (own === lastReading) options.value = found;
    };
    await Promise.all([readAddresses(), readOptions()]);
  }
  // The server can start with another port, and the app gives another object after a change in its files
  watch([server, () => state()?.state, () => state()?.port], () => void read(), {
    immediate: true,
  });

  const shown = computed(() => PARTS[addresses.value?.reach ?? "everyone"]);
  const reachText = computed(() => {
    const reach = addresses.value?.reach ?? "everyone";
    return reach === "everyone" ? null : REACH_TEXTS[reach];
  });

  const outside = shallowRef<Outside | null>(null);
  const isChecking = shallowRef(false);
  /** Why the app could not begin the check. */
  const failure = shallowRef<string | null>(null);
  const isRunning = computed(() => state()?.state === "running");

  /** The page only sends the user to what it has. */
  const silentStep = computed(() => {
    const hasHamachi = shown.value.includes("hamachi");
    if (outside.value?.ipv6) return hasHamachi ? "silentIpv6" : "silentOnly";
    if (hasHamachi) return "silent";
    return shown.value.includes("router") ? "silentRouter" : "silentFirewall";
  });
  const step = computed<keyof typeof OUTSIDE_TEXTS>(() => {
    const now = state()?.state;
    if (now === "starting") return "wait";
    if (now === "stopping" || now === "unknown") return now;
    if (now === "stopped") return "closed";
    if (now === undefined || isLoading.value) return "loading";
    if (addresses.value?.port === null) return "noPort";
    if (isChecking.value) return "checking";
    const result = outside.value?.result ?? "ask";
    return result === "silent" ? silentStep.value : result;
  });
  /** The service repeats its last answer for some time, and that only matters while it is bad. */
  const canBeOld = computed(() => {
    const isBad = ["silent", "another", "unsure"].includes(outside.value?.result ?? "ask");
    return isBad && !isChecking.value;
  });
  const hasResult = computed(() => outside.value !== null);
  const canCheck = computed(() => {
    const isReady = step.value === "ask" || (hasResult.value && !isChecking.value);
    return isReady && shown.value.includes("outside");
  });
  const publicAddress = computed(() => outside.value?.address ?? null);
  const isIpv6 = computed(() => outside.value?.ipv6 ?? false);

  /** The answer of an earlier check says nothing about the server of now. */
  let lastCheck = 0;
  async function check() {
    if (!canCheck.value) return;
    const own = ++lastCheck;
    isChecking.value = true;
    failure.value = null;
    let found: Outside | null = null;
    let problem: string | null = null;
    try {
      found = await checkFromOutside(server());
    } catch (reason) {
      problem = errorText(reason);
    }
    if (own !== lastCheck) return;
    outside.value = found;
    failure.value = problem;
    isChecking.value = false;
  }
  watch(isRunning, () => {
    lastCheck++;
    outside.value = null;
    failure.value = null;
    isChecking.value = false;
  });

  const access = computed<keyof typeof ACCESS_TEXTS>(() => {
    if (options.value === undefined) return "loading";
    // Without any option, the server has not created its file yet
    if (options.value === null || !Object.keys(options.value).length) return "unknown";
    return isTrue(options.value["white-list"] ?? "false") ? "on" : "off";
  });
  /** The server does not check the accounts of Minecraft. */
  const allowsFalseNames = computed(() => !isTrue(options.value?.["online-mode"] ?? "true"));

  const hamachiText = computed(() => {
    if (addresses.value?.hamachi) return "invite.hamachi.yours";
    const port = addresses.value?.port ?? USUAL_PORT;
    return port === USUAL_PORT ? "invite.hamachi.address" : "invite.hamachi.addressAndPort";
  });

  return {
    addresses,
    error,
    isLoading,
    read,
    shown,
    reachText,
    step,
    canBeOld,
    hasResult,
    publicAddress,
    isIpv6,
    isChecking,
    canCheck,
    failure,
    check,
    access,
    allowsFalseNames,
    hamachiText,
  };
}
