import { readonly, shallowRef } from "vue";
import {
  cancelCreation,
  createServer,
  isCreateError,
  type Arrived,
  type NewServerPlan,
} from "./api";

export interface Creation {
  name: string;
  /** Nothing until the game begins to arrive. */
  arrived: Arrived | null;
  isCancelling: boolean;
}

/** The server that the app creates now. It stays here because the creation goes on when the user goes
 * to another page. */
const current = shallowRef<Creation | null>(null);
const failure = shallowRef<{ reason: unknown } | null>(null);
const failed = shallowRef(0);

export const creation = readonly(current);
/** Why the last one failed, until the user has read it. */
export const creationFailure = readonly(failure);
/** How many have failed, to tell a new failure from one that stays. */
export const failedCreations = readonly(failed);
export const forgetCreationFailure = () => void (failure.value = null);

const isCancelling = () => current.value?.isCancelling ?? false;

/** Creates a server, and ends after `finish`, so that the app does not close between both. The user
 * can cancel it too late, when the server is already there, so `finish` can ask about it. */
export async function createNewServer(
  plan: NewServerPlan,
  finish: (path: string, isCancelled: () => boolean) => Promise<void>,
) {
  if (current.value) return;
  failure.value = null;
  current.value = { name: plan.name.trim(), arrived: null, isCancelling: false };
  let hasEnded = false;
  try {
    const path = await createServer(plan, (arrived) => {
      if (current.value && !hasEnded) current.value = { ...current.value, arrived };
    });
    hasEnded = true;
    await finish(path, isCancelling);
  } catch (reason) {
    if (!isCreateError(reason) || reason.code !== "cancelled") {
      failure.value = { reason };
      failed.value++;
    }
  }
  hasEnded = true;
  current.value = null;
}

const ASK_AGAIN_MS = 100;
const pause = () => new Promise((resolve) => setTimeout(resolve, ASK_AGAIN_MS));

export async function cancelNewServer() {
  if (!current.value || isCancelling()) return;
  current.value = { ...current.value, isCancelling: true };
  try {
    // The core can need a moment to begin, and then it has nothing to cancel yet
    while (isCancelling() && !(await cancelCreation())) await pause();
  } catch {
    // The user can try again
    if (current.value) current.value = { ...current.value, isCancelling: false };
  }
}
