<script setup lang="ts">
import { shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { openGameOptions, type Server } from "../api";
import { useErrorText } from "../errors";
import AppDialog from "./AppDialog.vue";

/** Opens the file of the options outside the app, after a warning. */
const { server, isOff } = defineProps<{ server: Server; isOff: boolean }>();
const { t } = useI18n();
const errorText = useErrorText();
const isAsking = shallowRef(false);
const error = shallowRef<string | null>(null);

async function open() {
  isAsking.value = false;
  error.value = null;
  try {
    await openGameOptions(server);
  } catch (reason) {
    error.value = errorText(reason);
  }
}
</script>

<template>
  <div>
    <button type="button" class="btn text-sm" @click="isAsking = true">{{ t("game.open") }}</button>
    <p v-if="error" role="alert" class="mt-1 text-sm text-warn">{{ error }}</p>
    <AppDialog v-if="isAsking" :title="t('game.openTitle')" @close="isAsking = false">
      <p>{{ t("game.openPassword") }}</p>
      <p v-if="server.runtime === 'docker'" class="text-warn">{{ t("game.openDocker") }}</p>
      <p v-else-if="!isOff" class="text-warn">{{ t("game.openRunning") }}</p>
      <template #actions>
        <button type="button" class="btn" autofocus @click="isAsking = false">
          {{ t("cancel") }}
        </button>
        <button type="button" class="btn btn-brand" @click="open">{{ t("game.openAction") }}</button>
      </template>
    </AppDialog>
  </div>
</template>
