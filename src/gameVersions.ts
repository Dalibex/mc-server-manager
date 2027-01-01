import { readonly, shallowRef } from "vue";
import { gameVersions, type GameVersions } from "./api";

/** The versions of the last time stay on the screen while the app asks again. */
const found = shallowRef<GameVersions | null>(null);
const failure = shallowRef<{ reason: unknown } | null>(null);
const isAsking = shallowRef(false);

export const versions = readonly(found);
/** It stays until there is an answer. */
export const versionsFailure = readonly(failure);
export const isAskingVersions = readonly(isAsking);

/** Whether a version is from before `1.<minor>`. An unknown one is not. */
export function isBefore(version: string | null, minor: number): boolean {
  const number = /^1\.(\d+)/.exec(version ?? "")?.[1];
  return number !== undefined && Number(number) < minor;
}

export async function loadVersions() {
  if (isAsking.value) return;
  isAsking.value = true;
  try {
    found.value = await gameVersions();
    failure.value = null;
  } catch (reason) {
    failure.value = { reason };
  }
  isAsking.value = false;
}
