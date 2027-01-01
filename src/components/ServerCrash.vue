<script setup lang="ts">
import { computed, shallowRef, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import { crashReport, openMods, type CrashReport, type Server } from "../api";
import { crashTextsOf, type CrashPlace } from "../crash";
import { useErrorText } from "../errors";
import { durationText } from "../usage";

/** Why a server closed by itself, and what the user can do. */
const { server, lines, busy } = defineProps<{
  server: Server;
  /** The last ones of its console. */
  lines: string;
  /** An action of the user is in progress. */
  busy: boolean;
}>();
const emit = defineEmits<{ go: [tab: Exclude<CrashPlace, "mods">] }>();
const { t, d } = useI18n();
const errorText = useErrorText();
const id = useId();

const report = shallowRef<CrashReport | null>(null);
/** What happened with the last button. */
const isCopied = shallowRef(false);
const error = shallowRef<string | null>(null);

/** An answer can arrive after the one of a later question. */
let lastTurn = 0;
async function load() {
  const turn = ++lastTurn;
  // Without a report, the last lines are still there
  const found = await crashReport(server).catch(() => null);
  if (!found || turn !== lastTurn) return;
  report.value = found;
  isCopied.value = false;
}
// A start can fail before the page sees it, and then the lines can be the same ones
watch(
  () => [lines, busy],
  () => {
    if (!busy) void load();
  },
  { immediate: true },
);

const texts = computed(() => (report.value ? crashTextsOf(report.value.cause) : null));
const cause = computed(() => report.value?.cause);
const mods = computed(() =>
  cause.value?.kind === "mods" || cause.value?.kind === "clientMod" ? cause.value.mods : [],
);
const files = computed(() => (cause.value?.kind === "duplicateMod" ? cause.value.files : []));
const problems = computed(() =>
  cause.value?.kind === "incompatibleMods" ? cause.value.problems : [],
);
/** When the world was saved, and whether something is not there. */
const savedText = computed(() => {
  const { saved = null, mayHaveLostChanges = false } = report.value ?? {};
  const parts = [
    saved === null ? "" : t("crash.saved", { date: d(saved * 1000, "long") }),
    mayHaveLostChanges ? t("crash.lost") : "",
  ];
  return parts.filter(Boolean).join(" ");
});

async function go(place: CrashPlace) {
  error.value = null;
  if (place !== "mods") {
    emit("go", place);
    return;
  }
  try {
    await openMods(server);
  } catch (reason) {
    error.value = errorText(reason);
  }
}

async function copy(text: string) {
  error.value = null;
  isCopied.value = false;
  try {
    await navigator.clipboard.writeText(text);
    isCopied.value = true;
  } catch {
    error.value = t("crash.copyFailed");
  }
}
</script>

<template>
  <section
    class="grid grid-cols-[minmax(0,1fr)] gap-4 rounded-xl border border-warn bg-raised p-4"
    :aria-labelledby="`${id}-title`"
  >
    <div class="grid gap-1">
      <h3 :id="`${id}-title`" class="text-lg font-medium wrap-anywhere text-warn">
        {{ texts ? t(`crash.title.${texts.title}`, texts.values) : t("crash.closed") }}
      </h3>
      <template v-if="report && texts">
        <p class="wrap-anywhere">{{ t(`crash.text.${texts.text}`, texts.values) }}</p>
        <ul v-if="mods.length" class="grid gap-1">
          <li v-for="(mod, index) in mods" :key="index" class="wrap-anywhere select-text">
            <template v-if="mods.length > 1">{{ mod.name }} · </template>
            {{ mod.file === null ? t("crash.noFile") : t("crash.file", { file: mod.file }) }}
          </li>
        </ul>
        <ul v-if="files.length" class="grid gap-1">
          <li v-for="(file, index) in files" :key="index" class="wrap-anywhere select-text">
            {{ t("crash.file", { file }) }}
          </li>
        </ul>
        <ul v-if="problems.length" class="grid list-disc gap-1 pl-5">
          <li v-for="(problem, index) in problems" :key="index" class="wrap-anywhere select-text">
            {{ t(`crash.problem.${problem.kind}`, { name: problem.name, other: problem.other }) }}
          </li>
        </ul>
        <p class="text-sm text-muted">
          {{
            t("crash.when", {
              date: d(report.closed * 1000, "long"),
              time: durationText(report.ran * 1000),
            })
          }}
        </p>
        <p v-if="savedText" class="text-sm text-muted">{{ savedText }}</p>
      </template>
    </div>
    <div v-if="report && texts" class="grid gap-3">
      <div class="grid gap-1">
        <h4 class="font-medium">{{ t("crash.whatToDo") }}</h4>
        <p>{{ t(`crash.step.${texts.step}`) }}</p>
      </div>
      <div class="flex flex-wrap items-center gap-3">
        <button v-if="texts.place" type="button" class="btn text-sm" @click="go(texts.place)">
          {{ t(`crash.place.${texts.place}`) }}
        </button>
        <button
          type="button"
          class="btn text-sm"
          :aria-describedby="`${id}-copy`"
          @click="copy(report.text)"
        >
          {{ t("crash.copy") }}
        </button>
        <p role="status" class="text-sm">{{ isCopied ? t("crash.copied") : "" }}</p>
      </div>
      <p :id="`${id}-copy`" class="text-sm text-muted">{{ t("crash.copyText") }}</p>
      <p v-if="error" role="alert" class="text-sm text-warn">{{ error }}</p>
    </div>
    <div v-if="lines" class="grid grid-cols-[minmax(0,1fr)] gap-1">
      <h4 :id="`${id}-lines`" class="text-sm text-muted">{{ t("crash.lastLines") }}</h4>
      <pre
        class="always-dark max-h-60 overflow-auto rounded-xl bg-panel p-4 text-xs whitespace-pre-wrap break-words select-text"
        role="region"
        tabindex="0"
        :aria-labelledby="`${id}-lines`"
        >{{ lines }}</pre
      >
    </div>
  </section>
</template>
