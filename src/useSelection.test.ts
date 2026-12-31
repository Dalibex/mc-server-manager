import { expect, test } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import type { Server } from "./api";
import { useSelection } from "./useSelection";

const list = (...paths: string[]) => paths.map((path) => ({ path }) as Server);

function open() {
  const servers = shallowRef<Server[]>([]);
  const selection = effectScope().run(() => useSelection(servers))!;
  const load = async (...paths: string[]) => {
    servers.value = list(...paths);
    await nextTick();
    return selection.selected.value?.path;
  };
  return { load, ...selection };
}

test("the app opens without a server on the screen", async () => {
  const { load, select, goHome, selected } = open();
  expect(await load("alpha", "beta")).toBeUndefined();
  select(list("beta")[0]);
  expect(selected.value?.path).toBe("beta");
  goHome();
  expect(selected.value).toBeUndefined();
});

test("a refresh does not move the page to another server", async () => {
  const { load, select } = open();
  await load("beta");
  select(list("beta")[0]);
  expect(await load("alpha", "beta")).toBe("beta");
});

test("goes to the start when the chosen server is not there any more", async () => {
  const { load, select } = open();
  await load("alpha", "beta");
  select(list("beta")[0]);
  expect(await load("alpha")).toBeUndefined();
  // Without a surprise when it comes back
  expect(await load("alpha", "beta")).toBeUndefined();
});
