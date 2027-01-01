import { takeWantedStart, type StartRequest } from "./api";

/** Tries again each start that needs an answer here. The user wanted it from the hidden icon, or a task
 * closed the server, and a task can do it with several servers at once. */
export async function tryWantedStarts(start: (path: string, request: StartRequest) => void) {
  for (;;) {
    const wanted = await takeWantedStart().catch(() => null);
    if (!wanted) return;
    start(wanted.server, wanted.request);
  }
}
