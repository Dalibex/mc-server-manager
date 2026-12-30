<script setup lang="ts">
import { onMounted, onUnmounted, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { keepInBackground, onAskBeforeClosing, stopAndExit } from "../api";
import AppDialog from "./AppDialog.vue";

const { t } = useI18n();
const step = shallowRef<"closed" | "asking" | "stopping">("closed");
const busy = shallowRef(false);
const error = shallowRef<string | null>(null);

async function run(action: () => Promise<void>) {
  busy.value = true;
  try {
    await action();
  } catch (reason) {
    error.value = String(reason);
  }
  busy.value = false;
}

function stop() {
  step.value = "stopping";
  void run(stopAndExit);
}

const keep = () =>
  run(() =>
    keepInBackground({
      tooltip: t("leave.tooltip"),
      open: t("leave.open"),
      quit: t("leave.stop"),
    }),
  );

const listening = onAskBeforeClosing(() => {
  error.value = null;
  if (step.value === "closed") step.value = "asking";
});
onMounted(() => listening);
onUnmounted(async () => (await listening)());
</script>

<template>
  <AppDialog
    v-if="step !== 'closed'"
    :title="step === 'asking' ? t('leave.title') : t('leave.stopping')"
    @close="step = 'closed'"
  >
    <p>{{ step === "asking" ? t("leave.text") : t("leave.stoppingText") }}</p>
    <p v-if="error" role="alert" class="text-warn">{{ error }}</p>
    <template #actions>
      <template v-if="step === 'asking'">
        <button type="button" class="btn" @click="step = 'closed'">{{ t("cancel") }}</button>
        <button type="button" class="btn" :disabled="busy" @click="keep">{{ t("leave.keep") }}</button>
        <button type="button" class="btn btn-brand" autofocus @click="stop">
          {{ t("leave.stop") }}
        </button>
      </template>
      <button v-else type="button" class="btn" autofocus @click="step = 'closed'">
        {{ t("leave.seeServers") }}
      </button>
    </template>
  </AppDialog>
</template>
