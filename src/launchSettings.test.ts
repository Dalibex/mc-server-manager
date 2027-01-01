import { beforeEach, expect, test, vi } from "vitest";
import * as api from "./api";
import { changeLaunchSettings, readLaunchOptions, saveFailure } from "./launchSettings";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const one = { path: "one" } as api.Server;
const two = { path: "two" } as api.Server;
let file: api.LaunchSettings;
const answer = () => ({ settings: file }) as api.LaunchOptions;

beforeEach(() => {
  file = { java: null, memoryMb: null, extraArgs: "", backups: { everyMinutes: null, keep: 10 } };
  vi.spyOn(api, "launchOptions").mockReset().mockImplementation(async () => answer());
  vi.spyOn(api, "saveLaunchSettings")
    .mockReset()
    .mockImplementation(async (_, changes) => {
      // A slow disk
      await new Promise((resolve) => setTimeout(resolve, 5));
      file = { ...file, ...changes };
      return answer();
    });
});

test("two quick changes of the same text are both saved", async () => {
  const add = (word: string) =>
    changeLaunchSettings(one, ({ settings }) => ({
      extraArgs: `${settings.extraArgs} ${word}`.trim(),
    }));
  await Promise.all([add("-first"), add("-second")]);
  expect(file.extraArgs).toBe("-first -second");
});

test("two parts of the window change only their own fields", async () => {
  await Promise.all([
    changeLaunchSettings(one, () => ({ memoryMb: 4096 })),
    changeLaunchSettings(one, ({ settings }) => ({ backups: { ...settings.backups, keep: 5 } })),
    changeLaunchSettings(one, ({ settings }) => ({
      backups: { ...settings.backups, everyMinutes: 30 },
    })),
  ]);
  expect(file).toEqual({
    java: null,
    memoryMb: 4096,
    extraArgs: "",
    backups: { everyMinutes: 30, keep: 5 },
  });
});

test("a save sends only what has changed", async () => {
  await changeLaunchSettings(one, () => ({ memoryMb: null }));
  expect(api.saveLaunchSettings).toHaveBeenCalledWith(one, { memoryMb: null });
});

test("a reading waits for the save on its way", async () => {
  const saving = changeLaunchSettings(one, () => ({ java: 21 }));
  expect((await readLaunchOptions(one)).settings.java).toBe(21);
  await saving;
});

test("a save that fails says it, and the next one works", async () => {
  vi.mocked(api.saveLaunchSettings).mockRejectedValueOnce("code:denied");
  const first = changeLaunchSettings(one, () => ({ java: 8 }));
  const second = changeLaunchSettings(one, () => ({ memoryMb: 2048 }));
  await expect(first).rejects.toBe("code:denied");
  expect((await second).settings).toMatchObject({ java: null, memoryMb: 2048 });
});

test("the reason of a save that failed waits for the user, until the next change", async () => {
  vi.mocked(api.saveLaunchSettings).mockRejectedValueOnce("code:denied");
  await changeLaunchSettings(one, () => ({ java: 8 })).catch(() => undefined);
  expect(saveFailure(one, "start")).toBe("code:denied");
  expect([saveFailure(two, "start"), saveFailure(one, "backups")]).toEqual([undefined, undefined]);
  await changeLaunchSettings(one, () => ({ java: 8 }));
  expect(saveFailure(one, "start")).toBeUndefined();
});

test("a server does not wait for another one", async () => {
  vi.mocked(api.launchOptions).mockImplementationOnce(() => new Promise(() => {}));
  void readLaunchOptions(one);
  expect(await readLaunchOptions(two)).toEqual(answer());
});
