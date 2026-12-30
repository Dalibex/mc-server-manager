<script setup lang="ts">
import { computed, useId } from "vue";
import { useI18n } from "vue-i18n";
import type { Field } from "../gameFields";

/** Every option except the message, which has its own editor. */
const { field, isChanged } = defineProps<{ field: Field; isChanged: boolean }>();
const model = defineModel<string>({ required: true });
const { t } = useI18n();
const id = useId();

const title = computed(() => (field.texts ? t(`game.options.${field.texts}`) : field.key));
const text = computed(() => (field.texts ? t(`game.options.${field.texts}-text`) : null));
const choices = computed(() => {
  const { control } = field;
  if (control.kind !== "choice") return [];
  const known = control.choices.map((name, index) => ({
    value: control.isOld ? String(index) : name,
    text: t(`game.names.${name}`),
  }));
  // The file can have a value that this app does not know
  const isKnown = known.some(({ value }) => value === model.value);
  return isKnown ? known : [{ value: model.value, text: model.value }, ...known];
});
</script>

<template>
  <div
    class="grid items-start gap-x-6 gap-y-2 border-l-2 pl-3 transition-colors sm:grid-cols-[minmax(0,1fr)_14rem]"
    :class="isChanged ? 'border-brand' : 'border-transparent'"
  >
    <div>
      <label :for="id" :class="{ 'font-mono text-sm break-all': !field.texts }">{{ title }}</label>
      <p v-if="text" :id="`${id}-text`" class="text-sm text-muted">{{ text }}</p>
      <p v-if="field.texts" class="font-mono text-xs text-muted select-text">{{ field.key }}</p>
    </div>
    <input
      v-if="field.control.kind === 'switch'"
      :id="id"
      type="checkbox"
      class="mt-1 size-5 sm:justify-self-end"
      :checked="model === 'true'"
      :aria-describedby="text ? `${id}-text` : undefined"
      @change="model = String(($event.target as HTMLInputElement).checked)"
    />
    <select
      v-else-if="field.control.kind === 'choice'"
      :id="id"
      v-model="model"
      class="field w-full"
      :aria-describedby="text ? `${id}-text` : undefined"
    >
      <option v-for="choice in choices" :key="choice.value" :value="choice.value">
        {{ choice.text }}
      </option>
    </select>
    <!-- With v-model, Vue would turn the text into a number. A strange number that is already in the
         file must not stop the user from saving the rest. -->
    <input
      v-else-if="field.control.kind === 'number'"
      :id="id"
      type="number"
      class="field w-full tabular-nums"
      :required="isChanged"
      :step="isChanged ? 1 : 'any'"
      :min="isChanged ? field.control.min : undefined"
      :max="isChanged ? field.control.max : undefined"
      :value="model"
      :aria-describedby="text ? `${id}-text` : undefined"
      @input="model = ($event.target as HTMLInputElement).value"
    />
    <input
      v-else
      :id="id"
      v-model="model"
      type="text"
      class="field w-full"
      autocomplete="off"
      spellcheck="false"
      :aria-describedby="text ? `${id}-text` : undefined"
    />
  </div>
</template>
