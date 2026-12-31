import { computed, shallowRef, watch } from "vue";
import { parseWhole } from "./wholeNumber";

/** The option of the list for a number that is not usual. */
export const CUSTOM = "custom";

interface Options {
  /** What the app has. Zero is an option of the list, such as "Off", and leaves the field empty. */
  value: () => number;
  usual: () => readonly number[];
  limits: () => { min: number; max: number };
  /** Returns whether it went well. */
  save: (number: number) => Promise<boolean>;
}

const textOf = (number: number) => (number ? String(number) : "");

/** A list with the usual numbers and a field for any other one. They always say the same. */
export function useNumberChoice({ value, usual, limits, save }: Options) {
  const text = shallowRef(textOf(value()));
  /** What the app is saving, or has just saved. */
  const sent = shallowRef<string | null>(null);
  const isWrong = shallowRef(false);
  const isFocused = shallowRef(false);
  /** The user has chosen the last option of the list, and has not written yet. */
  const isCustom = shallowRef(false);

  const listed = computed(() => {
    const written = text.value.trim();
    const same = usual().find((number) => textOf(number) === written);
    // The user has deleted the number to write another one
    const isCleared = same === 0 && value() !== 0 && sent.value !== "";
    return isCustom.value || isCleared ? CUSTOM : (same ?? CUSTOM);
  });

  function reset() {
    isCustom.value = false;
    isWrong.value = false;
    sent.value = null;
    text.value = textOf(value());
  }
  watch(value, () => {
    // A newer choice is on its way
    if (sent.value !== null && sent.value !== textOf(value())) return;
    const isWriting = isFocused.value && text.value !== sent.value;
    if (!isWriting) reset();
  });

  async function send(number: number) {
    isCustom.value = false;
    isWrong.value = false;
    const mine = textOf(number);
    text.value = mine;
    sent.value = mine;
    const isSaved = await save(number);
    if (sent.value !== mine) return;
    if (isSaved) sent.value = null;
    else reset();
  }

  return {
    text,
    listed,
    isWrong,
    isFocused,
    reset,
    choose(option: number | typeof CUSTOM) {
      if (option === CUSTOM) isCustom.value = true;
      else if (option === value() && sent.value === null) reset();
      else void send(option);
    },
    /** The text has changed. */
    typed() {
      isCustom.value = false;
      sent.value = null;
    },
    /** The user has ended to write. */
    finish() {
      const { min, max } = limits();
      const number = parseWhole(text.value, min, max);
      isWrong.value = number === null;
      if (number === value() && sent.value === null) reset();
      else if (number !== null && text.value !== sent.value) void send(number);
    },
  };
}
