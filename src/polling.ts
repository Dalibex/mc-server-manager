interface PollingOptions {
  task: () => Promise<void>;
  /** Milliseconds between the end of one run and the start of the next. */
  pause: number;
  isVisible: () => Promise<boolean>;
}

/** Repeats a task, one run at a time, except while nobody can see the window. */
export function startPolling({ task, pause, isVisible }: PollingOptions) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let running = false;
  let runAgain = false;
  let stopped = false;

  async function run() {
    clearTimeout(timer);
    if (running) {
      runAgain = true;
      return;
    }
    running = true;
    try {
      if (await isVisible()) await task();
    } catch {
      // The task shows its own errors. The next run must happen anyway.
    }
    running = false;
    if (stopped) return;
    timer = setTimeout(run, runAgain ? 0 : pause);
    runAgain = false;
  }

  void run();
  return {
    now: () => void run(),
    stop() {
      stopped = true;
      clearTimeout(timer);
    },
  };
}
