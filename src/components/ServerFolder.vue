<script setup lang="ts">
import { shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { openFolder, type Server } from "../api";
import { useErrorText } from "../errors";

/** Where the server is, with a button that opens the folder outside the app. */
const { server } = defineProps<{ server: Server }>();
const { t } = useI18n();
const errorText = useErrorText();
const error = shallowRef<string | null>(null);

async function open() {
  error.value = null;
  try {
    await openFolder(server);
  } catch (reason) {
    error.value = errorText(reason);
  }
}
</script>

<template>
  <div class="flex flex-wrap items-center justify-between gap-3 rounded-xl bg-raised p-4">
    <div class="min-w-0">
      <p class="text-sm text-muted">{{ t("location") }}</p>
      <p class="font-mono text-sm break-all select-text">{{ server.path }}</p>
      <p v-if="error" role="alert" class="mt-1 text-sm text-warn">{{ error }}</p>
    </div>
    <button type="button" class="btn text-sm" @click="open">{{ t("openFolder") }}</button>
  </div>
</template>
