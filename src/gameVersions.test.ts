import { expect, test, vi } from "vitest";
import * as api from "./api";
import {
  isAskingVersions,
  isBefore,
  loadVersions,
  versions,
  versionsFailure,
} from "./gameVersions";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const ask = vi.spyOn(api, "gameVersions");
const found = { releases: ["26.4.1"], snapshots: [] };

test("the failure stays while the app asks again, so that its button does too", async () => {
  ask.mockRejectedValueOnce({ code: "noAnswer", detail: "" });
  await loadVersions();
  expect(versionsFailure.value).toEqual({ reason: { code: "noAnswer", detail: "" } });

  ask.mockResolvedValueOnce(found);
  const again = loadVersions();
  expect([isAskingVersions.value, versionsFailure.value !== null]).toEqual([true, true]);
  await loadVersions();
  expect(ask, "a second press asks once").toHaveBeenCalledTimes(2);
  await again;
  expect([isAskingVersions.value, versionsFailure.value]).toEqual([false, null]);
  expect(versions.value).toEqual(found);
});

test("knows the versions from before another one", () => {
  const old = ["1.2.5", "1.4.7", "1.5", "1.7.10", "1.21.1", "26.3", "13w16a", "b1.7", null];
  expect(old.filter((version) => isBefore(version, 5))).toEqual(["1.2.5", "1.4.7"]);
  expect(old.filter((version) => isBefore(version, 7))).toEqual(["1.2.5", "1.4.7", "1.5"]);
});
