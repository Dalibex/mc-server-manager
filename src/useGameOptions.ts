import { computed, onMounted, onScopeDispose, shallowRef, watch } from "vue";
import { changeGameOptions, gameOptions, type GameOptions, type Server } from "./api";
import { useErrorText } from "./errors";

type Draft = Readonly<Record<string, string>>;

/** What the user has changed and not saved, by the path of the server. It stays while the app is
 * open, so nothing is lost when the user looks at another tab or server. */
const drafts = shallowRef<ReadonlyMap<string, Draft>>(new Map());

/** Whether some server has changes without saving. */
export const hasDrafts = computed(() =>
  [...drafts.value.values()].some((draft) => Object.keys(draft).length > 0),
);

/** The options of the file of a server, and the changes of the user. */
export function useGameOptions(server: () => Server, isOff: () => boolean) {
  const errorText = useErrorText();
  const saved = shallowRef<GameOptions | null>(null);
  const error = shallowRef<string | null>(null);
  const isSaved = shallowRef(false);
  let isSaving = false;

  const changes = computed<Draft>({
    get: () => drafts.value.get(server().path) ?? {},
    set: (draft) => (drafts.value = new Map(drafts.value).set(server().path, draft)),
  });
  const changeCount = computed(() => Object.keys(changes.value).length);

  /** Keeps the changes that the file does not have yet. */
  function keepWhile(isPending: (key: string, value: string) => boolean) {
    const kept = Object.entries(changes.value).filter(([key, value]) => isPending(key, value));
    changes.value = Object.fromEntries(kept);
  }

  function change(key: string, value: string) {
    changes.value = { ...changes.value, [key]: value };
    // Until a save ends, nobody knows what the file has
    if (!isSaving) keepWhile((key, value) => saved.value?.[key] !== value);
    isSaved.value = false;
  }

  async function read() {
    const options = await gameOptions(server());
    saved.value = options;
    // The user can have edited the file in another program
    keepWhile((key, value) => options[key] !== undefined && options[key] !== value);
  }

  async function run(action: () => Promise<void>) {
    error.value = null;
    try {
      await action();
    } catch (reason) {
      error.value = errorText(reason);
    }
  }

  async function save() {
    if (isSaving) return;
    isSaving = true;
    isSaved.value = false;
    await run(async () => {
      await changeGameOptions(server(), changes.value);
      // It keeps what the user changed in the meantime
      await read();
      isSaved.value = true;
    });
    isSaving = false;
  }

  const readAgain = () => void run(read);
  onMounted(readAgain);
  // The server writes its file when it starts
  watch(isOff, readAgain);
  window.addEventListener("focus", readAgain);
  onScopeDispose(() => window.removeEventListener("focus", readAgain));

  return {
    saved,
    changes,
    changeCount,
    error,
    isSaved,
    change,
    save,
    discard: () => (changes.value = {}),
  };
}
