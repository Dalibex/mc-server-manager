<script setup lang="ts">
import { onBeforeUnmount, onMounted, useId, useTemplateRef } from "vue";

defineProps<{ title: string }>();
const emit = defineEmits<{ close: [] }>();

const dialog = useTemplateRef("dialog");
const titleId = useId();

onMounted(() => dialog.value?.showModal());
// The browser returns the focus to the button that opened it
onBeforeUnmount(() => dialog.value?.close());
</script>

<template>
  <dialog
    ref="dialog"
    :aria-labelledby="titleId"
    class="m-auto w-full max-w-xl overscroll-contain rounded-2xl border border-line bg-panel p-6 text-text backdrop:bg-black/60"
    @close="emit('close')"
  >
    <h1 :id="titleId" class="text-lg font-semibold wrap-anywhere">{{ title }}</h1>
    <div class="mt-2 grid grid-cols-[minmax(0,1fr)] gap-3 wrap-anywhere text-muted"><slot /></div>
    <div class="mt-6 flex flex-wrap justify-end gap-2"><slot name="actions" /></div>
  </dialog>
</template>
