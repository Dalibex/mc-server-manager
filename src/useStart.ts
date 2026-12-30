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
  /** A start that waits until another server closes. */
  const waiting = shallowRef<(Attempt & { other: string }) | null>(null);
  const busy = shallowRef(false);
  const failure = shallowRef<{ path: string; text: string } | null>(null);

  async function run(server: Server, action: () => Promise<void>) {
    failure.value = null;
    busy.value = true;
    try {
      await action();
    } catch (error) {
      failure.value = { path: server.path, text: String(error) };
    }
    busy.value = false;
    refresh();
  }

  const start = (server: Server, request: StartRequest = {}) =>
    run(server, async () => {
      blocked.value = null;
      waiting.value = null;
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
      waiting.value = { server, request, other: server.path };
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
      waiting.value = { server: attempt.server, request: attempt.request, other: other.path };
    });
  }

  watch(states, () => {
    const next = waiting.value;
    const other = next && states.value.get(next.other);
    if (next && other && looksClosed(other)) void start(next.server, next.request);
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
    cancel() {
      blocked.value = null;
      waiting.value = null;
    },
  };
}
