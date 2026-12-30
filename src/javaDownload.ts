import { readonly, shallowRef } from "vue";
import { installJava } from "./api";

/** The bytes that have arrived. It stays here because the download continues when the user goes
 * to another part of the window. */
const downloaded = shallowRef<number | null>(null);

export const downloadedBytes = readonly(downloaded);

export async function downloadJava(needed: number | null) {
  downloaded.value = 0;
  try {
    await installJava(needed, (bytes) => (downloaded.value = bytes));
  } finally {
    downloaded.value = null;
  }
}
