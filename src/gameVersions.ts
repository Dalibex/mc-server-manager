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
