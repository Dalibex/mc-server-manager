import { expect, test, vi } from "vitest";
import * as api from "./api";
import { forgetSkins, imageOf, skinOf } from "./faces";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./preferences", () => ({ changePreferences: vi.fn() }));

const bytes = (...list: number[]) => new Uint8Array(list).buffer;

test("writes the bytes of an image as an address", () => {
  expect(imageOf(bytes(137, 80, 78, 71))).toBe("data:image/png;base64,iVBORw==");
  expect(imageOf(bytes())).toBeNull();
});

test("asks once for each player, and again after an error", async () => {
  forgetSkins();
  const ask = vi.spyOn(api, "playerSkin").mockResolvedValue(bytes(1));
  expect(await Promise.all([skinOf("Ana", "1"), skinOf("Ana", "1")])).toEqual([
    "data:image/png;base64,AQ==",
    "data:image/png;base64,AQ==",
  ]);
  expect(ask).toHaveBeenCalledTimes(1);

  ask.mockRejectedValueOnce("offline");
  expect(await skinOf("Leo", null)).toBeNull();
  expect(await skinOf("Leo", null)).not.toBeNull();
});

test("asks for a few players at the same time", async () => {
  forgetSkins();
  let open = 0;
  let most = 0;
  vi.spyOn(api, "playerSkin").mockImplementation(async () => {
    most = Math.max(most, ++open);
    await new Promise((resolve) => setTimeout(resolve, 1));
    open--;
    return bytes(1);
  });
  await Promise.all(Array.from({ length: 12 }, (_, index) => skinOf(`P${index}`, null)));
  expect(most).toBe(3);
});
