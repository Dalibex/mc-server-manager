import { computed, reactive, shallowRef, type Ref } from "vue";
import { backUp, type Server, type ServerState } from "./api";

interface Options {
  server: () => Server;
  state: () => ServerState | undefined;
  /** Another action goes on, such as a restore. */
  isBusy?: () => boolean;
  /** Why the last backup could not begin. The part of the window with the button shows it. */
  error: Ref<string | null>;
  explain: (reason: unknown) => string;
  /** The backup has begun, and the state must arrive now. */
  onSent: () => void;
}

/** Creates a backup, after the user says yes. `BackUpButton` shows it. */
export function useBackUp({ server, state, isBusy, error, explain, onSent }: Options) {
  const isAsking = shallowRef(false);
  /** From the click until the state of the server shows the work. */
  const isSending = shallowRef(false);
  const isWaiting = computed(
    () => Boolean(isBusy?.()) || isSending.value || Boolean(state()?.work),
  );
  const canBackUp = computed(() => {
    const now = state();
    return (
      !isWaiting.value &&
      server().data !== null &&
      (now?.state === "stopped" || (now?.state === "running" && now.control !== "none"))
    );
  });
  /** The name of the text that says why not. While something goes on, the window already shows it. */
  const whyNot = computed(() => {
    const now = state();
    if (isWaiting.value || canBackUp.value) return null;
    if (now?.state === "running") return "backups.noCommands";
    const isHidden = now?.state === "unknown" && now.reason.code === "hiddenJava";
    return isHidden ? "reason.hiddenJava" : "backups.notNow";
  });

  async function send() {
    // The server can have changed while the question was open
    if (!canBackUp.value) return;
    isAsking.value = false;
    error.value = null;
    isSending.value = true;
    try {
      await backUp(server());
      onSent();
    } catch (reason) {
      error.value = explain(reason);
    }
    isSending.value = false;
  }

  return reactive({
    canBackUp,
    whyNot,
    isAsking,
    isSending,
    ask: () => void (isAsking.value = canBackUp.value),
    close: () => void (isAsking.value = false),
    send,
  });
}
export type BackUp = ReturnType<typeof useBackUp>;
