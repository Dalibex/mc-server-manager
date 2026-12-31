import { expect, test } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import type { Server } from "./api";
import { useSelection } from "./useSelection";

const list = (...paths: string[]) => paths.map((path) => ({ path }) as Server);

function open() {
  const servers = shallowRef<Server[]>([]);
  const { selected, select } = effectScope().run(() => useSelection(servers))!;
  const load = async (...paths: string[]) => {
    servers.value = list(...paths);
    await nextTick();
    return selected.value?.path;
  };
  return { load, select, selected };
}

test("a refresh does not move the page to another server", async () => {
  const { load } = open();
  expect(await load("beta")).toBe("beta");
  // The new one goes first in the list, and the user has not chosen any
  expect(await load("alpha", "beta")).toBe("beta");
});

test("shows the first server when the chosen one is not there any more", async () => {
  const { load, select, selected } = open();
  await load("alpha", "beta");
  select(list("beta")[0]);
  expect(selected.value?.path).toBe("beta");
  expect(await load("alpha")).toBe("alpha");
  expect(await load()).toBeUndefined();
});
