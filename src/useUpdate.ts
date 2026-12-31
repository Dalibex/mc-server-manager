import { onScopeDispose, readonly, shallowRef } from "vue";
import { installUpdate, onUpdateChange, updateStatus, type UpdateStatus } from "./api";

/** The version of the app, and the new one when it is ready. The core looks for it. */
export function useUpdate() {
  const status = shallowRef<UpdateStatus | null>(null);
  /** Why the last try failed. */
  const failure = shallowRef<{ error: unknown } | null>(null);

  let turn = 0;
  async function look() {
    const mine = ++turn;
    // Without an answer, the app works the same
    const found = await updateStatus().catch(() => null);
    if (mine === turn) status.value = found;
  }
  const listening = onUpdateChange(() => void look());
  onScopeDispose(async () => (await listening)());
  void look();

  async function install() {
    if (status.value?.isInstalling) return;
    failure.value = null;
    await installUpdate().catch((error: unknown) => (failure.value = { error }));
  }

  return { status: readonly(status), failure: readonly(failure), install };
}
