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

test("the page of a new server stays while the list changes", async () => {
  const { load, select, goHome, openNew, page } = open();
  expect(page.value).toBe("home");
  openNew();
  await load("alpha");
  expect(page.value).toBe("new");
  select(list("alpha")[0]);
  expect(page.value).toBe("server");
  openNew();
  goHome();
  expect(page.value).toBe("home");
  select(list("alpha")[0]);
  await load();
  expect(page.value).toBe("home");
});

test("the page of the invitations belongs to the server on the screen", async () => {
  const { load, select, goHome, isInviting } = open();
  await load("alpha", "beta");
  const [alpha, beta] = list("alpha", "beta");
  for (const leave of [
    () => select(beta),
    // The user presses the same server in the panel
    () => select(alpha),
    () => goHome(),
    () => load("beta"),
  ]) {
    await load("alpha", "beta");
    select(alpha);
    isInviting.value = true;
    await load("alpha", "beta");
    expect(isInviting.value).toBe(true);
    await leave();
    expect(isInviting.value).toBe(false);
  }
});
