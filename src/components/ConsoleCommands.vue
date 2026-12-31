<script setup lang="ts">
import { computed, nextTick, shallowRef, useId, useTemplateRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { silenceOf } from "../commandAnswer";
import { useErrorText } from "../errors";
import type { SentCommand } from "../useCommands";

const { sent, blocked } = defineProps<{
  sent: readonly SentCommand[];
  /** Why the user cannot send commands now. */
  blocked: string | null;
}>();
const emit = defineEmits<{ send: [command: string]; clear: [] }>();
const { t, d } = useI18n();
const errorText = useErrorText();
const id = useId();

const output = useTemplateRef("output");
const command = shallowRef("");
/** How far back the arrow keys have gone. */
let back = 0;
/** What the user was writing before that. */
let written = "";

function send() {
  const text = command.value.trim();
  if (!text) return;
  back = 0;
  command.value = "";
  emit("send", text);
}

function recall(step: number) {
  const next = Math.min(Math.max(back + step, 0), sent.length);
  if (next === back) return;
  if (!back) written = command.value;
  back = next;
  command.value = back ? sent[sent.length - back].command : written;
}

watch(
  () => sent,
  async () => {
    await nextTick();
    output.value?.scrollTo({ top: output.value.scrollHeight });
  },
  { immediate: true },
);

const silenceText = (command: string, isGuess: boolean) =>
  t(`console.silence.${silenceOf(command, isGuess)}`);

/** The last answer, for people who cannot see the list. */
const answer = computed(() => {
  const last = sent[sent.length - 1];
  if (last?.result.kind === "failed") return errorText(last.result.error);
  if (last?.result.kind !== "answered") return "";
  return last.result.answer || silenceText(last.command, last.result.isGuess);
});
</script>

<template>
  <section class="flex min-h-0 flex-col gap-2" :aria-labelledby="`${id}-title`">
    <div class="flex min-h-8 flex-wrap items-center gap-2">
      <h3 :id="`${id}-title`" class="mr-auto font-medium">{{ t("console.commands") }}</h3>
      <button v-if="sent.length" type="button" class="chip" @click="emit('clear')">
        {{ t("console.clear") }}
      </button>
    </div>
    <div class="relative min-h-32 flex-1">
      <ol
        ref="output"
        class="always-dark absolute inset-0 space-y-3 overflow-auto rounded-xl bg-panel p-4 font-mono text-xs leading-5 select-text"
        tabindex="0"
        :aria-labelledby="`${id}-title`"
      >
        <li v-if="!sent.length" class="font-sans text-sm text-muted">
          {{ t("console.noCommands") }}
        </li>
        <li v-for="one in sent" :key="one.id" class="appear">
          <p class="flex items-baseline justify-between gap-3">
            <span class="break-words text-brand">&gt; {{ one.command }}</span>
            <time class="shrink-0 text-muted tabular-nums">{{ d(one.time, "time") }}</time>
          </p>
          <p v-if="one.result.kind === 'waiting'" class="text-muted">{{ t("console.waiting") }}</p>
          <p v-else-if="one.result.kind === 'failed'" class="break-words text-warn">
            {{ t("console.sendError") }}: {{ errorText(one.result.error) }}
          </p>
          <p v-else-if="one.result.kind === 'unknown'" class="text-muted">
            {{ t("console.lookInLog") }}
          </p>
          <p v-else-if="one.result.answer" class="whitespace-pre-wrap break-words">
            {{ one.result.answer }}
          </p>
          <p v-else class="text-muted">
            {{ silenceText(one.command, one.result.isGuess) }}
          </p>
          <p
            v-if="one.result.kind === 'answered' && one.result.isGuess && one.result.answer"
            class="text-muted"
          >
            {{ t("console.guess") }}
          </p>
        </li>
      </ol>
    </div>

    <p v-if="blocked" class="text-sm text-muted">{{ blocked }}</p>
    <form v-else class="flex gap-2" @submit.prevent="send">
      <label :for="`${id}-command`" class="sr-only">{{ t("console.command") }}</label>
      <input
        :id="`${id}-command`"
        v-model="command"
        type="text"
        class="field min-w-0 flex-1 font-mono text-sm"
        autocomplete="off"
        spellcheck="false"
        :placeholder="t('console.placeholder')"
        @keydown.up.prevent="recall(1)"
        @keydown.down.prevent="recall(-1)"
      />
      <button type="submit" class="btn">{{ t("console.send") }}</button>
    </form>
    <p role="status" class="sr-only">{{ answer }}</p>
  </section>
</template>
