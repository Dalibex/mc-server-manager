<script setup lang="ts">
import { computed, useId } from "vue";
import { useI18n } from "vue-i18n";
import { EULA } from "../eula";
import { memoryText } from "../memory";

/** What the app is about to create, and the two ways to do it. */
const { name, version, memoryMb } = defineProps<{
  name: string;
  version: string | null;
  memoryMb: number | null;
  /** Where it goes. Without a good name, the folder of the servers. */
  path: string;
  /** Something else than the name is missing. */
  isIncomplete: boolean;
}>();
/** The app never accepts the agreement for the user. */
const acceptsEula = defineModel<boolean>("acceptsEula", { required: true });
const emit = defineEmits<{ create: [isStart: boolean] }>();
const { t } = useI18n();
const id = useId();

const rows = computed(() => [
  { title: t("version"), text: version ?? "" },
  { title: t("newServer.memory"), text: memoryMb === null ? "" : memoryText(memoryMb) },
]);
</script>

<template>
  <section class="flex flex-col gap-4 rounded-xl bg-raised p-4" :aria-labelledby="`${id}-title`">
    <div>
      <h3 :id="`${id}-title`" class="text-sm text-muted">{{ t("newServer.summary") }}</h3>
      <p class="text-lg font-semibold wrap-anywhere" :class="{ 'text-muted': !name }">
        {{ name || t("newServer.noName") }}
      </p>
    </div>
    <dl class="grid gap-3">
      <div v-for="{ title, text } in rows" :key="title" class="flex justify-between gap-4">
        <dt class="text-muted">{{ title }}</dt>
        <dd class="min-h-6 font-medium tabular-nums">{{ text }}</dd>
      </div>
      <div>
        <dt class="text-muted">{{ t("newServer.place") }}</dt>
        <dd class="font-mono text-sm break-all select-text">{{ path }}</dd>
      </div>
    </dl>
    <p class="text-sm text-muted">{{ t("newServer.source") }}</p>
    <div class="mt-auto flex items-start gap-3 border-t border-line pt-4">
      <input
        :id="`${id}-eula`"
        v-model="acceptsEula"
        type="checkbox"
        class="mt-1 size-4 shrink-0"
        :aria-describedby="`${id}-link ${id}-note`"
      />
      <div class="min-w-0">
        <label :for="`${id}-eula`">{{ t("newServer.eula") }}</label>
        <p :id="`${id}-link`" class="text-sm break-all select-text">{{ EULA }}</p>
        <p :id="`${id}-note`" class="text-sm text-muted">{{ t("newServer.eulaNote") }}</p>
      </div>
    </div>
    <div class="grid gap-2">
      <button
        type="button"
        class="btn btn-brand"
        :disabled="isIncomplete || !acceptsEula"
        :aria-describedby="acceptsEula ? undefined : `${id}-note`"
        @click="emit('create', true)"
      >
        {{ t("newServer.createAndStart") }}
      </button>
      <button type="button" class="btn" :disabled="isIncomplete" @click="emit('create', false)">
        {{ t("newServer.create") }}
      </button>
    </div>
  </section>
</template>
