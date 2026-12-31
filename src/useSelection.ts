import { computed, shallowRef, watch, type Ref } from "vue";
import type { Server } from "./api";

/** The server on the screen, or none at the start of the app. It is the same one after the list
 * changes, unless it is not there any more. */
export function useSelection(servers: Readonly<Ref<readonly Server[]>>) {
  const chosen = shallowRef<string | null>(null);
  const selected = computed(() => servers.value.find(({ path }) => path === chosen.value));
  watch(servers, () => {
    // It must not take the user there if it comes back later
    if (!selected.value) chosen.value = null;
  });
  return {
    selected,
    select: ({ path }: Server) => void (chosen.value = path),
    goHome: () => void (chosen.value = null),
  };
}
