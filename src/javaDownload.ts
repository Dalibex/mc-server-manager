import { readonly, shallowRef } from "vue";
import { installJava } from "./api";

/** The bytes that have arrived. It stays here because the download continues when the user goes
 * to another part of the window. */
const downloaded = shallowRef<number | null>(null);
/** Why the last one failed, for whoever looks after it ends, and the version that it was for. */
const failure = shallowRef<{ needed: number | null; reason: unknown } | null>(null);
const finished = shallowRef(0);

export const downloadedBytes = readonly(downloaded);
export const downloadFailure = (needed: number | null) =>
  failure.value?.needed === needed ? failure.value.reason : null;
/** How many have ended well. It changes when there is another Java. */
export const finishedDownloads = readonly(finished);

export async function downloadJava(needed: number | null) {
  downloaded.value = 0;
  failure.value = null;
  try {
    await installJava(needed, (bytes) => (downloaded.value = bytes));
    finished.value++;
  } catch (reason) {
    failure.value = { needed, reason };
  }
  downloaded.value = null;
}
