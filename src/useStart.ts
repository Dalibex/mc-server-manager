import { computed, readonly, shallowRef, watch, type Ref } from "vue";
import { useI18n } from "vue-i18n";
import {
  acceptEula,
  killServer,
  looksClosed,
  startServer,
  stopServer,
  type Server,
  type ServerState,
  type StartProblem,
  type StartRequest,
} from "./api";
import { useErrorText } from "./errors";

interface Attempt {
  server: Server;
  request: StartRequest;
}

interface Options {
  servers: Readonly<Ref<Server[]>>;
  states: Readonly<Ref<ReadonlyMap<string, ServerState>>>;
  refresh: () => void;
}

/** Starts and stops servers, and remembers what the user has to solve before a start. */
export function useStart({ servers, states, refresh }: Options) {
  const { t } = useI18n();
  const errorText = useErrorText();
  /** The starts that need an answer, one for each server. The user sees the first one. */
  const questions = shallowRef<readonly (Attempt & { problem: StartProblem })[]>([]);
  const blocked = computed(() => questions.value[0] ?? null);
  /** The starts that wait until a server closes, by the path of the one that starts. */
  const waiting = shallowRef<ReadonlyMap<string, Attempt & { other: string }>>(new Map());
  /** The servers that the user has restarted, by path, until the core says that they start again. */
  const restarting = shallowRef<ReadonlySet<string>>(new Set());
  /** The ones that have got the order to start again. The next states already know it. */
  const restarted = new Set<string>();
  function setRestarting(path: string, isRestarting: boolean) {
    const next = new Set(restarting.value);
    if (isRestarting) next.add(path);
    else next.delete(path);
    restarted.delete(path);
    restarting.value = next;
  }

  const running = shallowRef(0);
  const busy = computed(() => running.value > 0);
  /** Why the last action of each server failed. */
  const failures = shallowRef<ReadonlyMap<string, unknown>>(new Map());
  /** How many questions and failures there have been, to tell a new one from one that stays. */
  const problemCount = shallowRef(0);

  const forgetQuestion = ({ path }: Server) =>
    void (questions.value = questions.value.filter(({ server }) => server.path !== path));

  function setFailure({ path }: Server, failure?: { error: unknown }) {
    const next = new Map(failures.value);
    if (failure) {
      next.set(path, failure.error);
      problemCount.value++;
    } else next.delete(path);
    failures.value = next;
  }

  function waitFor(other: Server, attempt: Attempt) {
    waiting.value = new Map(waiting.value).set(attempt.server.path, {
      ...attempt,
      other: other.path,
    });
  }

  function stopWaiting(server: Server) {
    const left = new Map(waiting.value);
    if (left.delete(server.path)) waiting.value = left;
  }

  /** The app closes, and a server that starts now would stop it. */
  function stopAllWaiting() {
    waiting.value = new Map();
    restarting.value = new Set();
  }

  async function run(server: Server, action: () => Promise<void>) {
    setFailure(server);
    running.value++;
    try {
      await action();
    } catch (error) {
      setFailure(server, { error });
    }
    running.value--;
    refresh();
  }

  const start = (server: Server, request: StartRequest = {}) =>
    run(server, async () => {
      forgetQuestion(server);
      stopWaiting(server);
      const problem = await startServer(server, servers.value, request);
      forgetQuestion(server);
      if (!problem) return;
      // From here on, it is the user who starts it
      const { isRetry: _, ...asked } = request;
      questions.value = [...questions.value, { server, request: asked, problem }];
      problemCount.value++;
    });

  const stop = (server: Server) => run(server, () => stopServer(server));
  const kill = (server: Server) => run(server, () => killServer(server));

  /** Stops a server and starts it again when it has closed. */
  const restart = (server: Server) =>
    run(server, async () => {
      const port = states.value.get(server.path)?.port ?? undefined;
      setRestarting(server.path, true);
      await stopServer(server).catch((error: unknown) => {
        setRestarting(server.path, false);
        throw error;
      });
      const request = { port: port === server.port ? undefined : port, allowLowMemory: true };
      waitFor(server, { server, request });
    });

  /** Continues with the start that was blocked. */
  function retry(changes: StartRequest = {}) {
    if (blocked.value) void start(blocked.value.server, { ...blocked.value.request, ...changes });
  }

  async function acceptEulaAndStart() {
    const attempt = blocked.value;
    if (!attempt) return;
    await run(attempt.server, async () => {
      forgetQuestion(attempt.server);
      await acceptEula(attempt.server);
      await start(attempt.server, attempt.request);
    });
  }

  async function stopOtherAndStart() {
    const attempt = blocked.value;
    if (attempt?.problem.kind !== "portInUse") return;
    const path = attempt.problem.server;
    const other = servers.value.find((server) => server.path === path);
    if (!other) return;
    forgetQuestion(attempt.server);
    await run(attempt.server, async () => {
      await stopServer(other).catch((reason: unknown) => {
        // The page of this server shows it, so it says which one could not stop
        throw t("start.otherFailed", { name: other.name, reason: errorText(reason) });
      });
      waitFor(other, { server: attempt.server, request: attempt.request });
    });
  }

  // Nobody can answer for a server that is gone, and another one can have its folder later
  watch(servers, (left) => {
    const isThere = (path: string) => left.some((server) => server.path === path);
    questions.value = questions.value.filter(({ server }) => isThere(server.path));
    failures.value = new Map([...failures.value].filter(([path]) => isThere(path)));
    for (const { server } of waiting.value.values()) {
      if (isThere(server.path)) continue;
      stopWaiting(server);
      setRestarting(server.path, false);
    }
  });

  watch(states, () => {
    for (const path of restarted) setRestarting(path, false);
    for (const { server, request, other } of waiting.value.values()) {
      const state = states.value.get(other);
      if (!state) continue;
      if (looksClosed(state)) void start(server, request).then(() => restarted.add(server.path));
      else if (state.error !== null) {
        // Docker could not stop it, and the state of that server explains why
        stopWaiting(server);
        setRestarting(server.path, false);
        const name = servers.value.find(({ path }) => path === other)?.name ?? other;
        if (other !== server.path) setFailure(server, { error: t("start.otherNotStopped", { name }) });
      }
    }
  });

  return {
    blocked,
    busy,
    waiting: readonly(waiting),
    restarting: readonly(restarting),
    failures: readonly(failures),
    problemCount: readonly(problemCount),
    start,
    stop,
    restart,
    kill,
    retry,
    acceptEulaAndStart,
    stopOtherAndStart,
    /** The user does not want the start that waits. */
    stopWaiting(server: Server) {
      stopWaiting(server);
      setRestarting(server.path, false);
      // The core is the one that starts it, and a stop keeps it off
      if (states.value.get(server.path)?.willStart) void stop(server);
    },
    stopAllWaiting,
    /** The user has read why the last action failed. */
    forgetFailure: (server: Server) => setFailure(server),
    /** Closes the question about a start. */
    cancel() {
      questions.value = questions.value.slice(1);
    },
  };
}
