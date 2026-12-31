import { expect, test, vi } from "vitest";
import * as api from "./api";
import { downloadedBytes, downloadFailure, downloadJava, finishedDownloads } from "./javaDownload";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const install = vi.spyOn(api, "installJava");

test("the result of a download stays after it ends, for a dialog that opens later", async () => {
  install.mockRejectedValueOnce("code:timeout");
  // Nobody looks at what it returns, because its dialog has closed
  await downloadJava(21);
  expect([downloadFailure(21), finishedDownloads.value]).toEqual(["code:timeout", 0]);
  expect(downloadFailure(8), "another server needs another version").toBeNull();

  install.mockImplementationOnce(async (_, onProgress) => onProgress(50));
  const second = downloadJava(21);
  expect([downloadedBytes.value, downloadFailure(21)]).toEqual([50, null]);
  await second;
  expect([downloadedBytes.value, finishedDownloads.value]).toEqual([null, 1]);
});
