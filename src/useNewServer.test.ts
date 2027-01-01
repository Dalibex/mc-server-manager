import { beforeEach, expect, test, vi } from "vitest";
import { shallowRef } from "vue";
import * as api from "./api";
import { cancelNewServer, forgetCreationFailure } from "./newServer";
import { newServerForm } from "./newServerForm";
import { useNewServer } from "./useNewServer";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const createServer = vi.spyOn(api, "createServer");
vi.spyOn(api, "cancelCreation").mockResolvedValue(true);

const PATH = "/servers/New";
const plan: api.NewServerPlan = {
  name: "New",
  version: "26.4.1",
  memoryMb: 4096,
  port: 25565,
  acceptsEula: true,
};

/** `found` are the servers of the list after the creation. */
function open(found: string[] = [PATH]) {
  const servers = shallowRef<api.Server[]>([]);
  const app = {
    refresh: vi.fn(async () => {
      servers.value = found.map((path) => ({ path }) as api.Server);
    }),
    show: vi.fn(),
    showForm: vi.fn(),
    start: vi.fn(async () => {}),
    tellPlace: vi.fn(),
  };
  return { ...app, ...useNewServer({ servers, ...app }) };
}

beforeEach(() => {
  createServer.mockReset().mockResolvedValue(PATH);
  forgetCreationFailure();
  newServerForm.name = "New";
});

test("opens the new server and starts it", async () => {
  const { create, show, showForm, start, tellPlace } = open();
  await create(plan, true);
  expect(show).toHaveBeenCalledWith({ path: PATH });
  expect(start).toHaveBeenCalledWith({ path: PATH });
  expect([showForm, tellPlace].map((call) => call.mock.calls.length)).toEqual([0, 0]);
  expect(newServerForm.name, "the next one begins without it").toBe("");
});

test("does not start it when the user only wants to create it", async () => {
  const { create, show, start } = open();
  await create(plan, false);
  expect(show).toHaveBeenCalled();
  expect(start).not.toHaveBeenCalled();
});

test("does not start it after a cancel that came too late", async () => {
  const { create, refresh, show, start } = open();
  const load = refresh.getMockImplementation()!;
  refresh.mockImplementation(async () => {
    void cancelNewServer();
    await load();
  });
  await create(plan, true);
  expect(show, "it is there, and the user has to know").toHaveBeenCalled();
  expect(start).not.toHaveBeenCalled();
});

test("opens the form with what the user wrote after a failure", async () => {
  createServer.mockRejectedValue({ code: "diskFull" });
  const { create, refresh, showForm, start } = open();
  await create(plan, true);
  expect(showForm).toHaveBeenCalled();
  expect(newServerForm.name).toBe("New");
  expect([refresh, start].map((call) => call.mock.calls.length)).toEqual([0, 0]);
});

test("a cancel does not move the user to another page", async () => {
  createServer.mockRejectedValue({ code: "cancelled" });
  const { create, show, showForm } = open();
  await create(plan, true);
  expect([show, showForm].map((call) => call.mock.calls.length)).toEqual([0, 0]);
});

test("says where the server is when it is not in the list", async () => {
  const { create, show, start, tellPlace } = open(["/other/Old"]);
  await create(plan, true);
  expect(tellPlace).toHaveBeenCalledWith(PATH);
  expect([show, start].map((call) => call.mock.calls.length)).toEqual([0, 0]);
});
