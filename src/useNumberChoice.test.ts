import { expect, test } from "vitest";
import { effectScope, nextTick, shallowRef } from "vue";
import { CUSTOM, useNumberChoice } from "./useNumberChoice";

function open(start: number, isGood = true) {
  const value = shallowRef(start);
  const saved: number[] = [];
  /** The answers that the test has not given yet. */
  const answers: (() => void)[] = [];
  const choice = effectScope().run(() =>
    useNumberChoice({
      value: () => value.value,
      usual: () => [0, 30, 60],
      limits: () => ({ min: 5, max: 1440 }),
      save: (number) =>
        new Promise((resolve) => {
          saved.push(number);
          answers.push(() => {
            if (isGood) value.value = number;
            resolve(isGood);
          });
        }),
    }),
  )!;
  const answer = async () => {
    answers.shift()?.();
    await nextTick();
    await nextTick();
  };
  const shown = () => [choice.listed.value, choice.text.value];
  const write = (text: string) => {
    choice.text.value = text;
    choice.typed();
  };
  return { ...choice, value, saved, answer, shown, write };
}

test("the list follows what the user writes", async () => {
  const choice = open(0);
  expect(choice.shown()).toEqual([0, ""]);
  choice.write("45");
  expect(choice.shown()).toEqual([CUSTOM, "45"]);
  choice.write("60");
  expect(choice.shown()).toEqual([60, "60"]);
  choice.finish();
  await choice.answer();
  expect([choice.saved, choice.shown()]).toEqual([[60], [60, "60"]]);
  choice.write("");
  expect(choice.shown()).toEqual([CUSTOM, ""]);
});

test("does not save a number out of the limits", () => {
  const choice = open(30);
  choice.write("3");
  choice.finish();
  expect([choice.saved, choice.isWrong.value]).toEqual([[], true]);
  choice.reset();
  expect([choice.shown(), choice.isWrong.value]).toEqual([[30, "30"], false]);
});

test("the last option of the list waits for the user", () => {
  const choice = open(30);
  choice.choose(CUSTOM);
  expect([choice.shown(), choice.saved]).toEqual([[CUSTOM, "30"], []]);
  choice.write("30");
  expect(choice.shown()).toEqual([30, "30"]);
});

test("after a save that fails, it shows what the app has", async () => {
  const choice = open(0, false);
  choice.choose(60);
  expect(choice.shown()).toEqual([60, "60"]);
  await choice.answer();
  expect(choice.shown()).toEqual([0, ""]);
});

test("choosing off shows it at once", async () => {
  const choice = open(60);
  choice.choose(0);
  expect(choice.shown()).toEqual([0, ""]);
  await choice.answer();
  expect(choice.shown()).toEqual([0, ""]);
});

test("an answer does not replace what the user is writing", async () => {
  const choice = open(0);
  choice.isFocused.value = true;
  choice.write("15");
  choice.finish();
  choice.write("2");
  await choice.answer();
  expect([choice.value.value, choice.shown()]).toEqual([15, [CUSTOM, "2"]]);
});

test("the last choice wins, also if it is the number of before", async () => {
  const choice = open(60);
  choice.choose(0);
  choice.choose(60);
  await choice.answer();
  await choice.answer();
  expect([choice.saved, choice.value.value, choice.shown()]).toEqual([[0, 60], 60, [60, "60"]]);
});
