<script setup lang="ts">
import { computed, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import { isDockerClosed, lastBackup, type Backup, type Server, type ServerState } from "../api";
import { useGigabytes } from "../gigabytes";
import type { BackUp } from "../useBackUp";
import AppDialog from "./AppDialog.vue";

/** The button that creates a backup, with its question. The part of the window around it shows the
 * error, if there is one. */
const { backups } = defineProps<{
  server: Server;
  state: ServerState | undefined;
  /** The ones that the server has. They say how much space the new one will take. */
  backups: readonly Backup[] | null;
  backUp: BackUp;
  /** It is not the first thing to do in its part of the window. */
  isQuiet?: boolean;
}>();
const { t } = useI18n();
const id = useId();
const gigabytes = useGigabytes();
const button = useTemplateRef("button");
defineExpose({ focus: () => button.value?.focus() });

const last = computed(() => lastBackup(backups ?? []));
const size = (bytes: number) => gigabytes(bytes / 1024 ** 2);
</script>

<template>
  <div class="flex flex-wrap items-center gap-3">
    <!-- A disabled button loses the focus, and it comes back here after the question -->
    <button
      ref="button"
      type="button"
      class="btn"
      :class="{ 'btn-brand': !isQuiet }"
      :aria-disabled="!backUp.canBackUp"
      :aria-describedby="backUp.whyNot ? id : undefined"
      @click="backUp.ask"
    >
      {{ t("backups.create") }}
    </button>
    <p v-if="backUp.whyNot" :id="id" class="text-sm text-muted">{{ t(backUp.whyNot) }}</p>
    <AppDialog
      v-if="backUp.isAsking"
      :title="t('backups.createTitle', { name: server.name })"
      @close="backUp.close"
    >
      <p>{{ t("backups.createText") }}</p>
      <p class="font-medium text-text">
        <template v-if="last">{{ t("backups.createSize", { size: size(last.size) }) }}</template>
        <template v-else-if="backups">{{ t("backups.createFirst") }}</template>
      </p>
      <p v-if="isDockerClosed(state)" class="text-warn">{{ t("backups.keepDockerClosed") }}</p>
      <!-- The server can close or open meanwhile -->
      <p v-if="backUp.whyNot" role="status" class="text-warn">{{ t(backUp.whyNot) }}</p>
      <template #actions>
        <button type="button" class="btn" autofocus @click="backUp.close">{{ t("cancel") }}</button>
        <button
          type="button"
          class="btn btn-brand"
          :aria-disabled="!backUp.canBackUp"
          @click="backUp.send"
        >
          {{ t("backups.createAction") }}
        </button>
      </template>
    </AppDialog>
  </div>
</template>
