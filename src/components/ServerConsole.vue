<script setup lang="ts">
import { computed, nextTick, shallowRef, useId, useTemplateRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { looksClosed, sendCommand, type Server, type ServerState } from "../api";
import { useErrorText } from "../errors";
import { useConsole } from "../useConsole";

const { server, state } = defineProps<{ server: Server; state: ServerState | undefined }>();
const { t } = useI18n();
const errorText = useErrorText();
const inputId = useId();
const { lines, error, refresh } = useConsole(() => server);

const colors = {
  command: "text-brand",
  error: "text-danger",
  warning: "text-warn",
  normal: "",
};

const output = useTemplateRef("output");
const followsEnd = shallowRef(true);

function noticeScroll() {
  const box = output.value;
  if (box) followsEnd.value = box.scrollHeight - box.scrollTop - box.clientHeight < 40;
}

function goToEnd() {
  output.value?.scrollTo({ top: output.value.scrollHeight });
  followsEnd.value = true;
}

/** The answer to the last command, for people who cannot see the console. */
const answer = shallowRef("");
let isWaitingForAnswer = false;

watch(lines, async () => {
  const last = lines.value[lines.value.length - 1];
  if (isWaitingForAnswer && last && last.kind !== "command") {
    answer.value = last.text;
    isWaitingForAnswer = false;
  }
  if (!followsEnd.value) return;
  await nextTick();
  goToEnd();
});

const command = shallowRef("");
const sendError = shallowRef<string | null>(null);
/** The commands of this session. The arrow keys bring them back. */
const history: string[] = [];
let position = 0;

const blocked = computed(() => {
  if (!state || looksClosed(state)) return t("console.off");
  if (state.state === "starting" && state.control === "none") return t("wait");
  return state.control === "none" ? t("console.readOnly") : null;
});

async function send() {
  const text = command.value.trim();
  if (!text) return;
  history.push(text);
  position = history.length;
  command.value = "";
  sendError.value = null;
  isWaitingForAnswer = true;
  followsEnd.value = true;
  try {
    await sendCommand(server, text);
  } catch (reason) {
    sendError.value = errorText(reason);
  }
  refresh();
}

function recall(step: number) {
  position = Math.min(Math.max(position + step, 0), history.length);
  command.value = history[position] ?? "";
}
</script>

<template>
  <section class="flex min-h-80 flex-1 flex-col gap-3" :aria-label="t('console.label', { name: server.name })">
    <p v-if="error" role="alert" class="text-warn">{{ t("console.error") }}: {{ errorText(error) }}</p>
    <div class="relative min-h-0 flex-1">
      <div
        ref="output"
        class="absolute inset-0 overflow-auto rounded-xl bg-panel p-4 font-mono text-xs leading-5 select-text"
        role="log"
        aria-live="off"
        tabindex="0"
        :aria-label="t('console.label', { name: server.name })"
        @scroll.passive="noticeScroll"
      >
        <p v-if="!lines.length" class="text-muted">{{ t("console.empty") }}</p>
        <p
          v-for="line in lines"
          :key="line.key"
          class="min-h-5 whitespace-pre-wrap break-words"
          :class="colors[line.kind]"
        >
          {{ line.text }}
        </p>
      </div>
      <button
        v-if="!followsEnd"
        type="button"
        class="btn absolute right-6 bottom-4 border border-line text-sm"
        @click="goToEnd"
      >
        {{ t("console.toEnd") }}
      </button>
    </div>

    <p v-if="blocked" class="text-sm text-muted">{{ blocked }}</p>
    <form v-else class="flex gap-2" @submit.prevent="send">
      <label :for="inputId" class="sr-only">{{ t("console.command") }}</label>
      <input
        :id="inputId"
        v-model="command"
        type="text"
        class="field min-w-0 flex-1 font-mono text-sm"
        autocomplete="off"
        spellcheck="false"
        :placeholder="t('console.placeholder')"
        @keydown.up.prevent="recall(-1)"
        @keydown.down.prevent="recall(1)"
      />
      <button type="submit" class="btn">{{ t("console.send") }}</button>
    </form>
    <p role="status" class="sr-only">{{ answer }}</p>
    <p v-if="sendError" role="alert" class="text-sm text-warn">
      {{ t("console.sendError") }}: {{ sendError }}
    </p>
  </section>
</template>
