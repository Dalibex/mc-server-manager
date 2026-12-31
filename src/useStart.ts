import { readonly, shallowRef, watch, type Ref } from "vue";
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
  const blocked = shallowRef<(Attempt & { problem: StartProblem }) | null>(null);
  /** The starts that wait until a server closes, by the path of the one that starts. */
  const waiting = shallowRef<ReadonlyMap<string, Attempt & { other: string }>>(new Map());
  const busy = shallowRef(false);
  const failure = shallowRef<{ path: string; error: unknown } | null>(null);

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
  const stopAllWaiting = () => void (waiting.value = new Map());

  async function run(server: Server, action: () => Promise<void>) {
    failure.value = null;
    busy.value = true;
    try {
      await action();
    } catch (error) {
      failure.value = { path: server.path, error };
    }
    busy.value = false;
    refresh();
  }

  const start = (server: Server, request: StartRequest = {}) =>
    run(server, async () => {
      blocked.value = null;
      stopWaiting(server);
      const problem = await startServer(server, servers.value, request);
      if (problem) blocked.value = { server, request, problem };
    });

  const stop = (server: Server) => run(server, () => stopServer(server));
  const kill = (server: Server) => run(server, () => killServer(server));

  /** Stops a server and starts it again when it has closed. */
  const restart = (server: Server) =>
    run(server, async () => {
      const port = states.value.get(server.path)?.port ?? undefined;
      await stopServer(server);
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
      blocked.value = null;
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
    blocked.value = null;
    await run(attempt.server, async () => {
      await stopServer(other);
      waitFor(other, { server: attempt.server, request: attempt.request });
    });
  }

  watch(states, () => {
    for (const { server, request, other } of waiting.value.values()) {
      const state = states.value.get(other);
      if (!state) continue;
      if (looksClosed(state)) void start(server, request);
      // Docker could not stop it, and its error explains why
      else if (state.error !== null) stopWaiting(server);
    }
  });

  return {
    blocked: readonly(blocked),
    busy: readonly(busy),
    waiting: readonly(waiting),
    failure: readonly(failure),
    start,
    stop,
    restart,
    kill,
    retry,
    acceptEulaAndStart,
    stopOtherAndStart,
    stopWaiting,
    stopAllWaiting,
    /** Closes the question about a start. */
    cancel() {
      blocked.value = null;
    },
  };
}
