<script setup lang="ts">
import { onBeforeUnmount, onMounted, useId, useTemplateRef } from "vue";
import TitleBar from "./TitleBar.vue";

/** While it is locked, Escape does not close it. */
const { isLocked } = defineProps<{ title: string; isLocked?: boolean }>();
const emit = defineEmits<{ close: [] }>();

const dialog = useTemplateRef("dialog");
const titleId = useId();

onMounted(() => dialog.value?.showModal());
// The browser returns the focus to the button that opened it
onBeforeUnmount(() => dialog.value?.close());
</script>

<!-- It fills the window, because nothing out of an open dialog answers, and the user must still be able
     to move and close the window -->
<template>
  <dialog
    ref="dialog"
    :aria-labelledby="titleId"
    class="size-full max-h-none max-w-none grid-rows-[auto_minmax(0,1fr)] bg-transparent text-text outline-none backdrop:bg-black/60 open:grid"
    @cancel="isLocked && $event.preventDefault()"
    @close="emit('close')"
  >
    <div class="row-start-2 grid min-h-0 place-items-center p-4">
      <div
        class="dialog-box max-h-full w-full max-w-xl overflow-y-auto overscroll-contain rounded-2xl border border-line bg-panel p-6"
      >
        <h1 :id="titleId" class="text-lg font-semibold wrap-anywhere">{{ title }}</h1>
        <div class="mt-2 grid grid-cols-[minmax(0,1fr)] gap-3 wrap-anywhere text-muted"><slot /></div>
        <div class="mt-6 flex flex-wrap justify-end gap-2"><slot name="actions" /></div>
      </div>
    </div>
    <!-- After the rest, so that the focus begins in the question -->
    <TitleBar class="row-start-1" />
  </dialog>
</template>
