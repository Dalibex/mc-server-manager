import { computed, shallowRef, watch, type Ref } from "vue";
import type { Server } from "./api";

/** The server on the screen. It is the same one after the list changes, unless it is not there any
 * more. */
export function useSelection(servers: Readonly<Ref<readonly Server[]>>) {
  const chosen = shallowRef<string | null>(null);
  const selected = computed(() => servers.value.find(({ path }) => path === chosen.value));
  watch(servers, ([first]) => {
    if (!selected.value) chosen.value = first?.path ?? null;
  });
  return { selected, select: ({ path }: Server) => void (chosen.value = path) };
}
