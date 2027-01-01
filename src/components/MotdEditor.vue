<script setup lang="ts">
import { shallowRef, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import { insertCode, insertSymbol, MOTD_COLORS, MOTD_STYLES, MOTD_SYMBOLS } from "../motd";
import MotdPreview from "./MotdPreview.vue";

const { id, name, players, icon, disabled } = defineProps<{
  /** The id of the text box, for the label of the parent. */
  id: string;
  /** The ids of the texts of the parent that explain it. */
  describedBy?: string;
  name: string;
  players: string;
  icon: string | null;
  disabled: boolean;
}>();
const model = defineModel<string>({ required: true });
const { t } = useI18n();

/** Two lines with a color for each word. The codes count too. */
const MAX_LENGTH = 300;
/** How each button of a style shows what it does. */
const LOOKS = {
  bold: "font-bold",
  italic: "italic",
  underlined: "underline",
  strikethrough: "line-through",
  obfuscated: "",
  reset: "",
};
const CODES = [
  ...MOTD_COLORS.map(({ code, name, hex }) => ({
    code,
    hex,
    label: `motd.color.${name}`,
    look: "",
  })),
  ...MOTD_STYLES.map(({ code, name }) => ({
    code,
    hex: null,
    label: `motd.style.${name}`,
    look: LOOKS[name],
  })),
];
const GUIDE = ["codes", "order", "reset", "lists"] as const;

const field = useTemplateRef("field");
const buttons = useTemplateRef("buttons");
/** The only button of the toolbar that Tab reaches. The arrows go to the others. */
const active = shallowRef(0);

function focusButton(index: number) {
  active.value = (index + CODES.length) % CODES.length;
  buttons.value?.[active.value]?.focus();
}

function insert(text: string, how: typeof insertCode) {
  const box = field.value;
  if (!box) return;
  const result = how(box.value, box.selectionStart, box.selectionEnd, text);
  if (result.text.length > MAX_LENGTH) return;
  // Written here too, so the selection can be set now
  box.value = result.text;
  box.focus();
  box.setSelectionRange(result.start, result.end);
  model.value = result.text;
}

/** No new line when there are two already. */
function beforeInput(event: InputEvent) {
  const box = field.value;
  if (!box || event.inputType !== "insertLineBreak") return;
  const rest = box.value.slice(0, box.selectionStart) + box.value.slice(box.selectionEnd);
  if (rest.includes("\n")) event.preventDefault();
}

/** A pasted text can have more lines than the game shows. */
function input() {
  const box = field.value;
  if (!box) return;
  const kept = box.value.split("\n").slice(0, 2).join("\n");
  if (kept !== box.value) box.value = kept;
  model.value = kept;
}
</script>

<template>
  <div class="grid grid-cols-[minmax(0,1fr)] gap-2">
    <textarea
      :id="id"
      ref="field"
      rows="2"
      class="field resize-none font-mono text-sm disabled:opacity-60"
      spellcheck="false"
      autocomplete="off"
      :maxlength="MAX_LENGTH"
      :disabled="disabled"
      :aria-describedby="describedBy"
      :value="model"
      @beforeinput="beforeInput"
      @input="input"
    />

    <div role="toolbar" :aria-label="t('motd.toolbar')" class="flex flex-wrap gap-1">
      <button
        v-for="({ code, hex, label, look }, index) in CODES"
        :key="code"
        ref="buttons"
        type="button"
        class="flex h-8 min-w-8 items-center justify-center rounded-lg bg-line text-sm hover:bg-line/70 disabled:opacity-60"
        :class="{ 'px-2': !hex }"
        :tabindex="index === active ? 0 : -1"
        :aria-label="hex ? t(label) : undefined"
        :title="hex ? t(label) : undefined"
        :disabled="disabled"
        @click="insert(code, insertCode)"
        @focus="active = index"
        @keydown.right.prevent="focusButton(index + 1)"
        @keydown.left.prevent="focusButton(index - 1)"
        @keydown.home.prevent="focusButton(0)"
        @keydown.end.prevent="focusButton(CODES.length - 1)"
      >
        <span
          v-if="hex"
          class="size-5 rounded border border-control"
          :style="{ backgroundColor: hex }"
        />
        <span v-else :class="look">{{ t(label) }}</span>
      </button>
    </div>

    <div
      role="group"
      :aria-label="t('motd.symbols')"
      class="flex flex-wrap gap-1 [font-variant-emoji:text]"
    >
      <button
        v-for="symbol in MOTD_SYMBOLS"
        :key="symbol"
        type="button"
        class="grid size-8 place-items-center rounded-lg bg-line hover:bg-line/70 disabled:opacity-60"
        :disabled="disabled"
        @click="insert(symbol, insertSymbol)"
      >
        {{ symbol }}
      </button>
    </div>

    <MotdPreview :text="model" :name="name" :players="players" :icon="icon" />

    <details class="text-sm text-muted">
      <summary class="cursor-pointer hover:text-text">{{ t("motd.guide.title") }}</summary>
      <ul class="mt-2 list-disc pl-5">
        <li v-for="point in GUIDE" :key="point">{{ t(`motd.guide.${point}`) }}</li>
      </ul>
      <ul class="mt-2 grid grid-cols-2 gap-x-4 gap-y-1 sm:grid-cols-3">
        <li v-for="{ code, label } in CODES" :key="code">
          <code class="font-mono text-text select-text">§{{ code }}</code> {{ t(label) }}
        </li>
      </ul>
    </details>
  </div>
</template>
