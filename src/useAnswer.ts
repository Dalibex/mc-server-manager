import { readonly, shallowRef, watch } from "vue";

/** Asks the core about what the user writes, such as a name. Only the answer to the last question
 * counts, and the one of before stays until it arrives. */
export function useAnswer<Question, Answer>(
  question: () => Question,
  ask: (question: Question) => Promise<Answer>,
) {
  const answer = shallowRef<Answer | null>(null);
  watch(
    question,
    async (asked, _, onCleanup) => {
      let isLast = true;
      onCleanup(() => (isLast = false));
      const found = await ask(asked);
      if (isLast) answer.value = found;
    },
    { immediate: true },
  );
  return readonly(answer);
}
