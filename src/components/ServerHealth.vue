<script setup lang="ts">
import { computed, nextTick, shallowRef, useId, useTemplateRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { forgetRecovery, type Server, type ServerState } from "../api";
import type { CrashPlace } from "../crash";
import { agoText, dayOf } from "../day";
import { useWorkErrorText } from "../errors";
import { healthOf, type Sentence } from "../health";
import { useTaskTexts } from "../taskTexts";
import { useBackUp } from "../useBackUp";
import { useBackups } from "../useBackups";
import BackUpButton from "./BackUpButton.vue";
import ServerCrash from "./ServerCrash.vue";
import WarningSign from "./WarningSign.vue";

/** Says at once whether the server is doing well, or what needs attention. */
const { server, state, now, closed, hasFailed, hasWorld } = defineProps<{
  server: Server;
  state: ServerState;
  now: number;
  /** When a stopped server closed, if the app knows it. */
  closed: number | null;
  /** The last action of the user failed. */
  hasFailed: boolean;
  hasWorld: boolean;
}>();
const emit = defineEmits<{
  changed: [];
  /** The card has gone with the focus in it. */
  gone: [];
  /** The user can do something about a failure in another tab. */
  go: [tab: Exclude<CrashPlace, "mods">];
}>();
const { t, d, locale } = useI18n();
const { atText } = useTaskTexts();
const id = useId();
const { backups, areAutomatic } = useBackups(
  () => server,
  () => state,
);
const error = shallowRef<string | null>(null);
const backUp = useBackUp({
  server: () => server,
  state: () => state,
  error,
  explain: useWorkErrorText(),
  onSent: () => emit("changed"),
});
// Another one has begun, such as an automatic one
watch(
  () => Boolean(state.work),
  (isWorking) => {
    if (isWorking) error.value = null;
  },
);

const health = computed(() =>
  // The app is still looking, and the text would change at once
  backups.value === undefined
    ? null
    : healthOf({
        server,
        state,
        backups: backups.value,
        now,
        closed,
        hasFailed,
        hasWorld,
        cannotBackUp: error.value !== null,
        hasAutomaticBackups: areAutomatic.value === true,
      }),
);
/** The question stays until the user answers it, although the server closes meanwhile. */
const isShown = computed(() => health.value !== null || backUp.isAsking);
const card = useTemplateRef("card");
watch(isShown, (isShown) => {
  if (!isShown && card.value?.contains(document.activeElement)) void nextTick(() => emit("gone"));
});

const button = useTemplateRef("button");
/** This button goes with the error, so the focus goes to the other one. */
function dismiss() {
  button.value?.focus();
  error.value = null;
}

/** The user wants to know why the server closed by itself before the app started it again. */
const isExplained = shallowRef(false);
/** This button goes too when the app has forgotten it. */
async function forget() {
  button.value?.focus();
  isExplained.value = false;
  await forgetRecovery(server);
  emit("changed");
}
/** When the server closed by itself, and how many times in a row if there are several. */
const recoveredText = computed(() => {
  if (!state.recovered) return "";
  const { closed, times } = state.recovered;
  const time = closed * 1000;
  const values = { at: atText(new Date(time)), date: d(time, "day") };
  const when = t(`health.closed.${dayOf(time, now)}`, values);
  return times > 1 ? `${when} ${t("health.timesInARow", { times })}` : when;
});

function textOf(sentence: Sentence) {
  const { name } = sentence;
  if ("time" in sentence) return t(name, { time: agoText(sentence.time, now, locale.value) });
  return "count" in sentence ? t(name, sentence.count) : t(name);
}
/** Under the title, the date goes with its own problem. */
function lineOf(sentence: Sentence) {
  const text = textOf(sentence);
  return sentence.name === "warning.recovered" ? `${text}. ${recoveredText.value}` : text;
}
const facts = computed(() => health.value?.facts.map(textOf).join(" "));
</script>

<template>
  <section
    v-if="isShown"
    ref="card"
    class="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 rounded-xl bg-raised p-4"
    :aria-labelledby="health ? id : undefined"
  >
    <div v-if="health" class="flex min-w-0 flex-1 basis-80 items-start gap-3">
      <WarningSign v-if="health.mood === 'bad'" class="mt-0.5 size-6" />
      <svg
        v-else
        viewBox="0 0 16 16"
        class="mt-0.5 size-6 shrink-0"
        :class="health.mood === 'good' ? 'text-brand' : 'text-muted'"
        aria-hidden="true"
      >
        <path
          d="M8 1.750a6.250 6.250 0 1 0 0 12.500a6.250 6.250 0 1 0 0-12.500M5.250 8.250 7.250 10.250 10.750 6"
          fill="none"
          stroke="currentColor"
          stroke-width="1.500"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </svg>
      <div class="min-w-0">
        <!-- A screen reader hears the title when it changes, and not the minutes below -->
        <h3
          :id="id"
          class="text-lg font-semibold"
          :class="{ 'text-brand': health.mood === 'good', 'text-warn': health.mood === 'bad' }"
        >
          <span role="status">{{ textOf(health.title) }}</span>
        </h3>
        <p v-if="health.title.name === 'warning.recovered'" class="text-sm text-muted">
          {{ recoveredText }}
        </p>
        <ul v-if="health.others.length">
          <li v-for="other in health.others" :key="other.name">{{ lineOf(other) }}</li>
        </ul>
        <p v-if="facts" class="text-sm text-muted">{{ facts }}</p>
        <div v-if="state.recovered" class="mt-3 flex flex-wrap gap-3">
          <button
            type="button"
            class="btn"
            :aria-expanded="isExplained"
            @click="isExplained = !isExplained"
          >
            {{ t("crash.why") }}
          </button>
          <button type="button" class="btn" @click="forget">{{ t("work.dismiss") }}</button>
        </div>
      </div>
    </div>
    <BackUpButton
      v-if="server.data !== null"
      ref="button"
      :server="server"
      :state="state"
      :backups="backups ?? null"
      :back-up="backUp"
      :is-quiet="health?.mood !== 'bad'"
    />
    <div v-if="error" class="flex w-full flex-wrap items-start justify-between gap-3">
      <p role="alert" class="min-w-0 flex-1 break-words text-warn select-text">{{ error }}</p>
      <button type="button" class="btn" @click="dismiss">{{ t("work.dismiss") }}</button>
    </div>
  </section>
  <ServerCrash
    v-if="state.recovered && isExplained"
    :key="state.recovered.closed"
    :server="server"
    :lines="state.recovered.lines"
    :busy="false"
    :will-start="state.willStart"
    is-open-again
    @go="emit('go', $event)"
  />
</template>
