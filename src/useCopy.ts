import { onScopeDispose, shallowRef } from "vue";

const SHOWN_MS = 2000;

/** The window on Linux can have no modern clipboard. The old way copies what is selected. */
async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const focused = document.activeElement;
    const box = document.createElement("textarea");
    box.value = text;
    box.style.position = "fixed";
    document.body.append(box);
    box.select();
    const isCopied = document.execCommand("copy");
    box.remove();
    if (focused && "focus" in focused) (focused as HTMLElement).focus({ preventScroll: true });
    return isCopied;
  }
}

/** Copies a text, and tells how it went: for a moment if it is good, or until the next try. */
export function useCopy() {
  const result = shallowRef<"idle" | "copied" | "failed">("idle");
  let timer: ReturnType<typeof setTimeout> | undefined;
  onScopeDispose(() => clearTimeout(timer));

  async function copy(text: string) {
    const isCopied = await copyText(text);
    clearTimeout(timer);
    result.value = isCopied ? "copied" : "failed";
    if (isCopied) timer = setTimeout(() => (result.value = "idle"), SHOWN_MS);
  }
  return { copy, result };
}
