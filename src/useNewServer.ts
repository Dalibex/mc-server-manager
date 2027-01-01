import type { Ref } from "vue";
import type { NewServerPlan, Server } from "./api";
import { createNewServer, creationFailure } from "./newServer";
import { clearNewServerForm } from "./newServerForm";

interface Options {
  servers: Readonly<Ref<readonly Server[]>>;
  /** Reads the list again. It shows its own errors. */
  refresh: () => Promise<void>;
  show: (server: Server) => void;
  showForm: () => void;
  start: (server: Server) => Promise<void>;
  /** The new server is not in the list, because the folder has changed or cannot be read. */
  tellPlace: (path: string) => void;
}

/** Creates a server, and takes the user to it, or to what went wrong. They can be on another page, or
 * without a window, when it ends. */
export function useNewServer({ servers, refresh, show, showForm, start, tellPlace }: Options) {
  async function create(plan: NewServerPlan, isStart: boolean) {
    await createNewServer(plan, async (path, isCancelled) => {
      clearNewServerForm();
      await refresh();
      const server = servers.value.find((one) => one.path === path);
      if (!server) return tellPlace(path);
      show(server);
      if (isStart && !isCancelled()) await start(server);
    });
    // The form has what the user wrote, and says what went wrong
    if (creationFailure.value) showForm();
  }
  return { create };
}
