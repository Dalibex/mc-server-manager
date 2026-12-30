<script setup lang="ts">
import { computed, onMounted, onUnmounted, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { keepInBackground, onAskBeforeClosing, stopAndExit, type NeedsApp } from "../api";
import { useErrorText } from "../errors";
import AppDialog from "./AppDialog.vue";

const { t } = useI18n();
const errorText = useErrorText();
const step = shallowRef<"closed" | "asking" | "stopping">("closed");
const reason = shallowRef<NeedsApp>("servers");
const busy = shallowRef(false);
const stopText = computed(() => t(reason.value === "servers" ? "leave.stop" : "leave.close"));
const error = shallowRef<string | null>(null);

async function run(action: () => Promise<void>) {
  busy.value = true;
  try {
    await action();
  } catch (failure) {
    error.value = errorText(failure);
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
      quit: stopText.value,
    }),
  );

const listening = onAskBeforeClosing((why) => {
  error.value = null;
  reason.value = why;
  if (step.value === "closed") step.value = "asking";
});
onMounted(() => listening);
onUnmounted(async () => (await listening)());
</script>

<template>
  <AppDialog
    v-if="step !== 'closed'"
    :key="step"
    :title="step === 'asking' ? t(`leave.title.${reason}`) : t('leave.stopping')"
    @close="step = 'closed'"
  >
    <p>{{ step === "asking" ? t(`leave.text.${reason}`) : t("leave.stoppingText") }}</p>
    <p v-if="error" role="alert" class="text-warn">{{ error }}</p>
    <template #actions>
      <template v-if="step === 'asking'">
        <button type="button" class="btn" autofocus @click="step = 'closed'">
          {{ t("cancel") }}
        </button>
        <button type="button" class="btn" :disabled="busy" @click="keep">{{ t("leave.keep") }}</button>
        <button type="button" class="btn btn-brand" @click="stop">
          {{ stopText }}
        </button>
      </template>
      <button v-else type="button" class="btn" autofocus @click="step = 'closed'">
        {{ t("leave.seeServers") }}
      </button>
    </template>
  </AppDialog>
</template>
