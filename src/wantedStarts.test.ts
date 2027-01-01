import { expect, test, vi } from "vitest";
import * as api from "./api";
import { tryWantedStarts } from "./wantedStarts";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

test("tries every start that waits, as the server was running", async () => {
  const take = vi.spyOn(api, "takeWantedStart").mockResolvedValue(null);
  take.mockResolvedValueOnce({ server: "one", request: { port: 25570, allowLowMemory: true } });
  take.mockResolvedValueOnce({ server: "two", request: {} });
  const start = vi.fn();
  await tryWantedStarts(start);
  expect(start.mock.calls).toEqual([
    ["one", { port: 25570, allowLowMemory: true }],
    ["two", {}],
  ]);

  take.mockRejectedValueOnce("code:closing");
  await tryWantedStarts(start);
  expect(start).toHaveBeenCalledTimes(2);
});
