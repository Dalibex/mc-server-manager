import { expect, test } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import { useAnswer } from "./useAnswer";

const settle = () => new Promise((resolve) => setTimeout(resolve));

test("only the answer to the last question counts", async () => {
  const question = shallowRef("a");
  const answers = new Map<string, (text: string) => void>();
  const ask = (asked: string) =>
    new Promise<string>((resolve) => answers.set(asked, resolve));
  const answer = effectScope().run(() => useAnswer(() => question.value, ask))!;
  expect(answer.value).toBeNull();
  answers.get("a")?.("A");
  await settle();
  expect(answer.value).toBe("A");

  question.value = "b";
  await nextTick();
  question.value = "c";
  await nextTick();
  expect(answer.value, "the text does not blink").toBe("A");
  answers.get("c")?.("C");
  await settle();
  answers.get("b")?.("B");
  await settle();
  expect(answer.value).toBe("C");
});
