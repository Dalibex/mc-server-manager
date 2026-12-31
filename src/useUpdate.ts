import { computed, onScopeDispose, readonly, shallowRef } from "vue";
import { installUpdate, onUpdateChange, updateStatus, type UpdateStatus } from "./api";

/** The version of the app, and the new one when it is ready. The core looks for it. */
export function useUpdate() {
  const status = shallowRef<UpdateStatus | null>(null);
  /** Why the core refused the last try. */
  const refusal = shallowRef<{ error: unknown } | null>(null);
  const failure = computed(
    () => refusal.value ?? (status.value?.failure ? { error: status.value.failure } : null),
  );

  let turn = 0;
  async function look() {
    const mine = ++turn;
    // Without an answer, the app works the same
    const found = await updateStatus().catch(() => null);
    if (mine !== turn) return;
    // The refusal was about the version of before
    if (found?.next !== status.value?.next) refusal.value = null;
    status.value = found;
  }
  const listening = onUpdateChange(() => void look());
  onScopeDispose(async () => (await listening)());
  void look();

  /** The status arrives a bit later than a double click. */
  let isAsking = false;
  async function install() {
    if (isAsking || status.value?.isInstalling) return;
    isAsking = true;
    refusal.value = null;
    await installUpdate().catch((error: unknown) => (refusal.value = { error }));
    isAsking = false;
  }

  return { status: readonly(status), failure, install };
}
