<script setup lang="ts">
import { computed, useId } from "vue";
import { useI18n } from "vue-i18n";
import { useGigabytes } from "../gigabytes";
import { cancelNewServer, type Creation } from "../newServer";

/** The creation of a server that goes on, also while this is not on the screen. */
const { creation } = defineProps<{ creation: Creation }>();
const { t } = useI18n();
const gigabytes = useGigabytes();
const id = useId();

const step = computed(() => {
  const { arrived, isCancelling } = creation;
  if (isCancelling) return t("newServer.cancelling");
  if (!arrived) return t("newServer.asking");
  return t(arrived.done < arrived.size ? "newServer.downloading" : "newServer.finishing");
});
const megabytes = (bytes: number) => gigabytes(bytes / 1024 ** 2);
const amount = computed(() => {
  const { arrived } = creation;
  if (!arrived) return "";
  return t("newServer.arrived", { done: megabytes(arrived.done), size: megabytes(arrived.size) });
});
</script>

<template>
  <section class="grid gap-3 rounded-xl bg-raised p-4" :aria-labelledby="`${id}-title`">
    <h3 :id="`${id}-title`" class="font-medium wrap-anywhere">
      {{ t("newServer.creating", { name: creation.name }) }}
    </h3>
    <progress
      class="h-2 w-full"
      :max="creation.arrived?.size"
      :value="creation.arrived?.done"
      :aria-labelledby="`${id}-title`"
    />
    <div class="flex flex-wrap justify-between gap-x-4 text-sm text-muted">
      <!-- A screen reader says each step, and not each number -->
      <p role="status">{{ step }}</p>
      <p class="tabular-nums">{{ amount }}</p>
    </div>
    <div class="flex flex-wrap items-center justify-between gap-3">
      <p class="min-w-0 flex-1 basis-64 text-sm text-muted">{{ t("newServer.goesOn") }}</p>
      <button type="button" class="btn" :disabled="creation.isCancelling" @click="cancelNewServer">
        {{ t("cancel") }}
      </button>
    </div>
  </section>
</template>
