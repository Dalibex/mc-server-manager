<script setup lang="ts">
import { computed, shallowRef, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import {
  addOption,
  JAVA_OPTIONS,
  optionState,
  removeOption,
  repairOption,
  repeatedCollectors,
  type JavaSetup,
} from "../javaOptions";

const { setup } = defineProps<{ setup: JavaSetup }>();
/** The change is for the newest text, because another one can be on its way to the disk. */
const emit = defineEmits<{ change: [change: (newest: JavaSetup) => string] }>();
const { t } = useI18n();
const id = useId();

const options = computed(() =>
  JAVA_OPTIONS.map((option) => ({
    option,
    state: optionState(option, setup),
    flags: option.flags(setup.java ?? option.since).join(" "),
  })),
);

const repeated = computed(() => repeatedCollectors(setup).join(", "));

const text = shallowRef(setup.args);
/** What the user is writing must not change because an earlier save ends. */
let isWriting = false;
watch(
  () => setup.args,
  (args) => {
    if (!isWriting) text.value = args;
  },
);

function write() {
  isWriting = false;
  const args = text.value.trim();
  emit("change", () => args);
}
</script>

<template>
  <div class="grid gap-4">
    <div class="grid gap-1">
      <label :for="`${id}-args`" class="text-sm text-muted">{{ t("launch.extraArgs") }}</label>
      <input
        :id="`${id}-args`"
        v-model="text"
        type="text"
        class="field font-mono text-sm"
        spellcheck="false"
        autocomplete="off"
        placeholder="-XX:+UseZGC"
        :aria-describedby="`${id}-help`"
        @input="isWriting = true"
        @change="write"
      />
      <p :id="`${id}-help`" class="text-sm text-muted">{{ t("javaOptions.help") }}</p>
      <p v-if="repeated" role="alert" class="text-sm break-words text-warn">
        {{ t("javaOptions.repeated", { collectors: repeated }) }}
      </p>
    </div>

    <ul class="grid gap-2" :aria-label="t('javaOptions.title')">
      <li
        v-for="{ option, state, flags } in options"
        :key="option.id"
        class="grid gap-2 rounded-lg border p-3 transition-colors"
        :class="{
          'border-brand': state.kind === 'on',
          'border-warn': state.kind === 'broken',
          'border-line': state.kind !== 'on' && state.kind !== 'broken',
        }"
      >
        <div class="flex items-start justify-between gap-3">
          <div>
            <h4 :id="`${id}-${option.id}`" class="font-medium">
              {{ t(`javaOptions.${option.id}.title`) }}
            </h4>
            <p class="text-sm text-muted">{{ t(`javaOptions.${option.id}.text`) }}</p>
            <p class="text-sm text-muted">{{ t(`javaOptions.${option.id}.when`) }}</p>
          </div>
          <button
            v-if="state.kind === 'off'"
            type="button"
            class="btn shrink-0 text-sm"
            :aria-describedby="`${id}-${option.id}`"
            @click="emit('change', (newest) => addOption(option, newest))"
          >
            {{ t("javaOptions.add") }}
          </button>
          <button
            v-else-if="state.kind === 'on'"
            type="button"
            class="btn shrink-0 text-sm"
            :aria-describedby="`${id}-${option.id}`"
            @click="emit('change', (newest) => removeOption(option, newest.args))"
          >
            {{ t("javaOptions.remove") }}
          </button>
          <button
            v-else-if="state.kind === 'broken'"
            type="button"
            class="btn shrink-0 text-sm"
            :aria-describedby="`${id}-${option.id}`"
            @click="emit('change', (newest) => repairOption(option, newest))"
          >
            {{ t("javaOptions.repair") }}
          </button>
        </div>
        <p v-if="state.kind === 'broken'" role="alert" class="text-sm text-warn">
          {{ t("javaOptions.broken") }}
        </p>
        <p v-else-if="state.kind === 'inFile'" class="text-sm">{{ t("javaOptions.inFile") }}</p>
        <p v-else-if="state.kind === 'otherInFile'" class="text-sm break-words">
          {{ t("javaOptions.otherInFile", { collector: state.collector }) }}
        </p>
        <p v-else-if="state.kind === 'needsJava'" class="text-sm">
          {{ t("javaOptions.needsJava", { version: state.since }) }}
        </p>
        <details>
          <summary class="cursor-pointer text-sm text-muted hover:text-text">
            {{ t("javaOptions.show") }}
          </summary>
          <code class="mt-1 block font-mono text-xs break-words text-muted select-text">{{ flags }}</code>
        </details>
      </li>
    </ul>
  </div>
</template>
