import { computed, shallowRef } from "vue";
import {
  changeComposeOptions,
  composeOptions,
  gameOptions,
  type ComposeOptions,
  type GameOptions,
  type Server,
} from "./api";
import { changeable, composeFields, type ComposeGroup } from "./composeFields";
import { useOptionsFile } from "./useGameOptions";

/** What the server uses now, or nothing if the app cannot read it. */
const usedBy = (server: Server): Promise<GameOptions | null> =>
  server.data === null ? Promise.resolve(null) : gameOptions(server).catch(() => null);

/** The options of the Compose file of a server, and the changes of the user. */
export function useComposeOptions(server: () => Server, isOff: () => boolean) {
  const found = shallowRef<{ all: ComposeOptions; used: GameOptions | null } | null>(null);
  const fieldsOf = (group: ComposeGroup) =>
    found.value ? composeFields(found.value.all, found.value.used, group) : [];
  const all = computed(() => found.value?.all ?? null);
  const basic = computed(() => fieldsOf("basic"));
  const advanced = computed(() => fieldsOf("advanced"));

  const { changes, changeCount, error, isSaved, change, save, discard } = useOptionsFile(
    server,
    isOff,
    {
      name: "compose",
      isMissingWhenEmpty: false,
      async read(server) {
        const [all, used] = await Promise.all([composeOptions(server), usedBy(server)]);
        found.value = { all, used };
        return changeable([...basic.value, ...advanced.value]);
      },
      // The core refuses it if the file is not the one that the user sees
      write: (server, changes) => changeComposeOptions(server, all.value?.stamp ?? "", changes),
    },
  );
  return { all, basic, advanced, changes, changeCount, error, isSaved, change, save, discard };
}
