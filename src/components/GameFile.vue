<script setup lang="ts">
import { computed, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { openComposeFile, openGameOptions, type Server } from "../api";
import { useErrorText } from "../errors";
import AppDialog from "./AppDialog.vue";

/** Opens the file of the options outside the app, after a warning. */
const {
  server,
  isOff,
  file = "properties",
} = defineProps<{ server: Server; isOff: boolean; file?: "properties" | "compose" }>();
const { t } = useI18n();
const errorText = useErrorText();
const isAsking = shallowRef(false);
const error = shallowRef<string | null>(null);

const texts = computed(() => {
  if (file === "compose") {
    const warning = isOff ? null : t("docker.openRunning");
    return {
      button: t("docker.open"),
      title: t("docker.openTitle"),
      password: t("docker.openPassword"),
      warning,
    };
  }
  const isDocker = server.runtime === "docker";
  const running = isOff ? null : t("game.openRunning");
  return {
    button: t("game.open"),
    title: t("game.openTitle"),
    password: t("game.openPassword"),
    warning: isDocker ? t("game.openDocker") : running,
  };
});

async function open() {
  isAsking.value = false;
  error.value = null;
  try {
    await (file === "compose" ? openComposeFile(server) : openGameOptions(server));
  } catch (reason) {
    error.value = errorText(reason);
  }
}
</script>

<template>
  <div>
    <button type="button" class="btn text-sm" @click="isAsking = true">{{ texts.button }}</button>
    <p v-if="error" role="alert" class="mt-1 text-sm text-warn">{{ error }}</p>
    <AppDialog v-if="isAsking" :title="texts.title" @close="isAsking = false">
      <p>{{ texts.password }}</p>
      <p v-if="texts.warning" class="text-warn">{{ texts.warning }}</p>
      <template #actions>
        <button type="button" class="btn" autofocus @click="isAsking = false">
          {{ t("cancel") }}
        </button>
        <button type="button" class="btn btn-brand" @click="open">{{ t("game.openAction") }}</button>
      </template>
    </AppDialog>
  </div>
</template>
