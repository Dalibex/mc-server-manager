<script setup lang="ts">
import { useId } from "vue";

/** An option of the app that is on or off. `save` returns when it is saved, or could not be. */
const { isOn, save } = defineProps<{
  isOn: boolean;
  text: string;
  note?: string;
  save: (isOn: boolean) => Promise<void>;
}>();
const id = useId();

async function change(event: Event) {
  if (!(event.target instanceof HTMLInputElement)) return;
  const box = event.target;
  await save(box.checked);
  // After an error, the box goes back to what is saved
  box.checked = isOn;
}
</script>

<template>
  <div class="flex items-start gap-3">
    <input
      :id="id"
      type="checkbox"
      class="mt-1 size-4 shrink-0"
      :checked="isOn"
      :aria-describedby="note && `${id}-text`"
      @change="change"
    />
    <div>
      <label :for="id" class="text-text">{{ text }}</label>
      <p v-if="note" :id="`${id}-text`" class="text-sm">{{ note }}</p>
    </div>
  </div>
</template>
