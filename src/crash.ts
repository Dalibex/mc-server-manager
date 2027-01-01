import type { CrashCause } from "./api";

/** Where the user can do something about a cause. */
export type CrashPlace = "mods" | "settings" | "backups";

/** The names of the texts of a cause inside `crash` in the locales. */
export interface CrashTexts {
  title: string;
  text: string;
  step: string;
  /** The names and the numbers of those texts. */
  values: Record<string, string | number>;
  /** For a cause without a button, the text is enough. */
  place: CrashPlace | null;
}

/** With `isOpenAgain`, the app has already started the server again. */
export function crashTextsOf(cause: CrashCause, isOpenAgain = false): CrashTexts {
  const texts = (place: CrashPlace | null, more: Partial<CrashTexts> = {}): CrashTexts => ({
    title: cause.kind,
    text: cause.kind,
    step: cause.kind,
    values: {},
    place,
    ...more,
  });
  switch (cause.kind) {
    case "mods": {
      const values = { name: cause.mods[0]?.name ?? "" };
      if (cause.mods.length > 1) {
        return { title: "severalMods", text: "severalMods", step: "severalMods", values, place: "mods" };
      }
      const name = cause.isSure ? "failedMod" : "guessedMod";
      return { title: name, text: name, step: "failedMod", values, place: "mods" };
    }
    case "clientMod": {
      if (!cause.mods.length) return texts("mods", { title: "someClientMod", step: "someClientMod" });
      // It can be only for the game of the players, or have an error, so the advice is the same one
      return { ...crashTextsOf({ ...cause, kind: "mods" }), text: "clientMod" };
    }
    case "duplicateMod":
      return texts("mods", { values: { name: cause.name } });
    case "incompatibleMods": {
      // Another file in the folder does not change the version of the game or of its loader
      const isPlatform = cause.problems.map(({ kind }) => kind === "platform");
      if (!isPlatform.includes(true)) return texts("mods");
      return texts("mods", { step: isPlatform.includes(false) ? "mixedMods" : "platform" });
    }
    case "oldJava":
      if (cause.needed === null) return texts("settings");
      return texts("settings", { text: "neededJava", values: { needed: cause.needed } });
    case "newJava":
      if (cause.needed === null) return texts("settings");
      return texts("settings", { text: "neededOldJava", values: { needed: cause.needed } });
    case "noFreeMemory":
      return texts("settings", cause.mayNeed64Bits ? { step: "noFreeMemory64" } : {});
    case "outOfMemory":
    case "wrongAddress":
    case "portDenied":
      return texts("settings");
    case "damagedWorld":
      return texts("backups");
    case "unknown": {
      const { description } = cause;
      return texts(isOpenAgain ? null : "backups", {
        ...(isOpenAgain && { step: "ifAgain" }),
        ...(description !== null && { text: "described", values: { description } }),
      });
    }
    case "slowTick":
      if (cause.seconds === null) return texts(null);
      return texts(null, { text: "slowSeconds", values: { seconds: cause.seconds } });
    case "portInUse":
    case "worldInUse":
      return texts(null);
  }
}
