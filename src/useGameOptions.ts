import { computed, onMounted, onScopeDispose, shallowRef, watch } from "vue";
import { changeGameOptions, gameOptions, type GameOptions, type Server } from "./api";
import { useErrorText } from "./errors";

type Draft = Readonly<Record<string, string>>;

/** A file with options of a server. */
export interface OptionsFile<T extends Partial<Record<string, string | null>>> {
  name: string;
  /** Without any option, the server has not created its file yet. That says nothing about what the
   * user wants. In another file, it means that the app cannot change anything. */
  isMissingWhenEmpty: boolean;
  /** The options that the user can change. The ones that are not in the file have no value. */
  read: (server: Server) => Promise<T>;
  write: (server: Server, changes: GameOptions) => Promise<void>;
}

const PROPERTIES: OptionsFile<GameOptions> = {
  name: "server.properties",
  isMissingWhenEmpty: true,
  read: (server) => gameOptions(server),
  write: (server, changes) => changeGameOptions(server, changes),
};

/** What the user has changed and not saved, by the file and the path of the server. It stays while the
 * app is open, so nothing is lost when the user looks at another tab or server. */
const drafts = shallowRef<ReadonlyMap<string, Draft>>(new Map());

/** Whether some server has changes without saving. */
export const hasDrafts = computed(() =>
  [...drafts.value.values()].some((draft) => Object.keys(draft).length > 0),
);

/** The server is not there any more, and its changes would stop the app from closing. */
export function forgetDrafts({ path }: Server) {
  const others = [...drafts.value].filter(([id]) => !id.endsWith(` ${path}`));
  drafts.value = new Map(others);
}

/** The options in the `server.properties` of a server, and the changes of the user. */
export const useGameOptions = (server: () => Server, isOff: () => boolean) =>
  useOptionsFile(server, isOff, PROPERTIES);

/** The options of a file of a server, and the changes of the user. */
export function useOptionsFile<T extends Partial<Record<string, string | null>>>(
  server: () => Server,
  isOff: () => boolean,
  file: OptionsFile<T>,
) {
  const errorText = useErrorText();
  const saved = shallowRef<T | null>(null);
  /** The page also reads by itself, and that does not delete the error of what the user did. */
  const saveError = shallowRef<string | null>(null);
  const readError = shallowRef<string | null>(null);
  const error = computed(() => saveError.value ?? readError.value);
  const isSaved = shallowRef(false);
  let isSaving = false;

  const id = () => `${file.name} ${server().path}`;
  const changes = computed<Draft>({
    get: () => drafts.value.get(id()) ?? {},
    set: (draft) => (drafts.value = new Map(drafts.value).set(id(), draft)),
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
    const options = await file.read(server());
    readError.value = null;
    saved.value = options;
    if (file.isMissingWhenEmpty && !Object.keys(options).length) return;
    // The user can have edited the file in another program
    keepWhile((key, value) => options[key] !== undefined && options[key] !== value);
  }

  async function save() {
    if (isSaving) return;
    isSaving = true;
    isSaved.value = false;
    saveError.value = null;
    try {
      await file.write(server(), changes.value);
      // It keeps what the user changed in the meantime
      await read();
      isSaved.value = true;
    } catch (reason) {
      saveError.value = errorText(reason);
      // Another program can have changed the file, and the user has to see it before the next try
      readAgain();
    }
    isSaving = false;
  }

  const readAgain = () =>
    void read().catch((reason: unknown) => (readError.value = errorText(reason)));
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
    discard() {
      changes.value = {};
      saveError.value = null;
    },
  };
}
