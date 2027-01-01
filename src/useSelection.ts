import { computed, shallowRef, watch, type Ref } from "vue";
import type { Server } from "./api";

type Page = { kind: "home" | "new" } | { kind: "server"; path: string };

/** What is on the screen: a server, the page that creates one, or the start of the app. A server is
 * the same one after the list changes, unless it is not there any more. */
export function useSelection(servers: Readonly<Ref<readonly Server[]>>) {
  const chosen = shallowRef<Page>({ kind: "home" });
  const selected = computed(() => {
    const page = chosen.value;
    return page.kind === "server"
      ? servers.value.find(({ path }) => path === page.path)
      : undefined;
  });

  const goHome = () => void (chosen.value = { kind: "home" });
  watch(servers, () => {
    // It must not take the user there if it comes back later
    if (chosen.value.kind === "server" && !selected.value) goHome();
  });
  return {
    selected,
    page: computed(() => chosen.value.kind),
    select: ({ path }: Server) => void (chosen.value = { kind: "server", path }),
    openNew: () => void (chosen.value = { kind: "new" }),
    goHome,
  };
}
