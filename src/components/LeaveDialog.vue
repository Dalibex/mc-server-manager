<script setup lang="ts">
import { computed, onMounted, onUnmounted, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import {
  closingQuestionIsOpen,
  keepInBackground,
  onAskBeforeClosing,
  onClosingCancelled,
  stopAndExit,
  type ClosingQuestion,
} from "../api";
import { useErrorText } from "../errors";
import AppDialog from "./AppDialog.vue";

const { hasServers, hasDrafts } = defineProps<{
  /** The app has servers open, and they stop if it closes. */
  hasServers: boolean;
  /** The options of some server have changes without saving. */
  hasDrafts: boolean;
  /** A server closes to start again. */
  isRestarting: boolean;
  /** The app creates a server. */
  isCreating: boolean;
}>();
/** The app is about to close, so nothing else may start. */
const emit = defineEmits<{ stop: [] }>();
const { t } = useI18n();
const errorText = useErrorText();
const step = shallowRef<"closed" | "asking" | "stopping">("closed");
const question = shallowRef<ClosingQuestion>("servers");
const busy = shallowRef(false);
const stopText = computed(() => {
  if (question.value === "servers") return t("leave.stop");
  return t(hasServers ? "tray.stopAndQuit" : "leave.close");
});
const askText = computed(() => {
  // Only Windows has hidden icons behind an arrow
  const isOther = question.value === "tray" && !navigator.userAgent.includes("Windows");
  return t(isOther ? "leave.text.trayOther" : `leave.text.${question.value}`);
});
const keepText = computed(() => t(question.value === "tray" ? "leave.understood" : "leave.keep"));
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
  emit("stop");
  step.value = "stopping";
  void run(stopAndExit);
}

const keep = () =>
  run(async () => {
    await keepInBackground(question.value === "tray");
    // The page can only hide, and the next time the question must be a new one
    step.value = "closed";
  });

/** A double click on the X must not answer a question that nobody has read. */
const TIME_TO_READ = 1000;
let askedAt = 0;

const listening = onAskBeforeClosing((asked) => {
  void closingQuestionIsOpen();
  const isAgain = step.value === "asking" && question.value === asked;
  error.value = null;
  if (step.value === "stopping") return;
  if (isAgain && Date.now() - askedAt < TIME_TO_READ) return;
  if (!isAgain) askedAt = Date.now();
  question.value = asked;
  // The page needs the window for something else, such as an error that the user has seen
  if (asked === "unsaved" && !hasDrafts) return stop();
  step.value = "asking";
  // The user insists on closing the window. Nothing is lost: the servers save first.
  if (isAgain && !busy.value) {
    if (asked === "tray") void keep();
    else if (asked === "servers") stop();
  }
});
const cancelling = onClosingCancelled(() => {
  if (step.value === "stopping") step.value = "closed";
});
onMounted(() => listening);
onUnmounted(async () => {
  (await listening)();
  (await cancelling)();
});
</script>

<template>
  <AppDialog
    v-if="step !== 'closed'"
    :key="step"
    :title="step === 'asking' ? t(`leave.title.${question}`) : t('leave.stopping')"
    @close="step = 'closed'"
  >
    <p>{{ step === "asking" ? askText : t("leave.stoppingText") }}</p>
    <p v-if="step === 'asking' && question === 'servers'" class="text-sm">{{ t("leave.again") }}</p>
    <template v-if="step === 'asking'">
      <p v-if="hasDrafts && question !== 'unsaved'" class="text-warn">{{ t("leave.drafts") }}</p>
      <p v-if="isRestarting" class="text-warn">{{ t("leave.restarting") }}</p>
      <p v-if="isCreating" class="text-warn">{{ t("leave.creating") }}</p>
    </template>
    <p v-if="error" role="alert" class="text-warn">{{ error }}</p>
    <template #actions>
      <template v-if="step === 'asking'">
        <button
          v-if="question !== 'tray'"
          type="button"
          class="btn"
          autofocus
          @click="step = 'closed'"
        >
          {{ t("cancel") }}
        </button>
        <button
          type="button"
          class="btn"
          :class="{ 'order-1 btn-brand': question === 'tray' }"
          :autofocus="question === 'tray'"
          :disabled="busy"
          @click="keep"
        >
          {{ keepText }}
        </button>
        <button type="button" class="btn" :class="{ 'btn-brand': question !== 'tray' }" @click="stop">
          {{ stopText }}
        </button>
      </template>
      <button v-else type="button" class="btn" autofocus @click="step = 'closed'">
        {{ t("leave.seeServers") }}
      </button>
    </template>
  </AppDialog>
</template>
