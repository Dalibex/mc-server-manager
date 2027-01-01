import { computed, shallowRef, watch, type Ref } from "vue";
import type { Server } from "./api";

type Page = { kind: "home" | "new" } | { kind: "server"; path: string };

/** What is on the screen: a server, the page that creates one, or the start of the app. A server is
 * the same one after the list changes, unless it is not there any more. */
export function useSelection(servers: Readonly<Ref<readonly Server[]>>) {
  const chosen = shallowRef<Page>({ kind: "home" });
  /** The page of that server is the one to invite friends. */
  const isInviting = shallowRef(false);
  const selected = computed(() => {
    const page = chosen.value;
    return page.kind === "server"
      ? servers.value.find(({ path }) => path === page.path)
      : undefined;
  });

  function choose(page: Page) {
    chosen.value = page;
    isInviting.value = false;
  }
  const goHome = () => choose({ kind: "home" });
  watch(servers, () => {
    // It must not take the user there if it comes back later
    if (chosen.value.kind === "server" && !selected.value) goHome();
  });
  return {
    selected,
    page: computed(() => chosen.value.kind),
    isInviting,
    select: ({ path }: Server) => choose({ kind: "server", path }),
    openNew: () => choose({ kind: "new" }),
    goHome,
  };
}
