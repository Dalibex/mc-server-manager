<script setup lang="ts">
import { computed, onMounted, shallowRef, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import * as api from "../api";
import { useErrorText } from "../errors";
import { useGigabytes } from "../gigabytes";
import { finishedDownloads } from "../javaDownload";
import { isBroken, type JavaSetup } from "../javaOptions";
import { changeLaunchSettings, readLaunchOptions, saveFailure } from "../launchSettings";
import JavaDownload from "./JavaDownload.vue";
import JavaOptions from "./JavaOptions.vue";
import MemoryField from "./MemoryField.vue";

const { server, isOn } = defineProps<{ server: api.Server; isOn: boolean }>();
const { t } = useI18n();
const errorText = useErrorText();
const gigabytes = useGigabytes();
const id = useId();

const STEP = 512;

const options = shallowRef<api.LaunchOptions | null>(null);
/** The page also reads by itself, and that does not delete the error of what the user did. */
const saveError = computed(() => {
  const failure = saveFailure(server, "start");
  return failure === undefined ? null : errorText(failure);
});
const readError = shallowRef<string | null>(null);
const error = computed(() => saveError.value ?? readError.value);

const memorySource = computed(() => {
  if (!options.value) return "";
  const { source } = options.value.memory;
  return source.from === "file"
    ? t("launch.memoryFromFile", { file: source.file })
    : t(`launch.memoryFrom.${source.from}`);
});
const isJavaEnough = computed(() => {
  const { java, neededJava } = options.value ?? {};
  return Boolean(java) && (java?.major ?? 0) >= (neededJava ?? 0);
});
const automaticJava = computed(() => {
  const version = options.value?.recommendedJava?.version;
  return version ? t("launch.automaticVersion", { version }) : t("launch.automatic");
});
const setupOf = (all: api.LaunchOptions | null): JavaSetup => ({
  args: all?.settings.extraArgs ?? "",
  fileArgs: all?.fileArgs ?? "",
  java: all?.java?.major ?? null,
});
const javaSetup = computed(() => setupOf(options.value));

/** Another Java can refuse the options that are on. The section opens, because it says why. */
const isAdvancedOpen = shallowRef(false);
watch(
  () => isBroken(javaSetup.value),
  (broken) => (isAdvancedOpen.value ||= broken),
);

/** The game does not open with a Java that is too old. */
function javaText({ major, version }: api.Java) {
  const { neededJava, recommendedJava } = options.value ?? {};
  if (major < (neededJava ?? 0)) return t("launch.javaTooOld", { version });
  if (major === recommendedJava?.major) return t("launch.javaRecommended", { version });
  return `Java ${version}`;
}

async function load() {
  try {
    options.value = await readLaunchOptions(server);
    readError.value = null;
  } catch (reason) {
    readError.value = errorText(reason);
  }
}

/** Returns whether it went well. */
async function save(change: (newest: api.LaunchOptions) => Partial<api.LaunchSettings>) {
  try {
    options.value = await changeLaunchSettings(server, change);
  } catch {
    return false;
  }
  return true;
}

function noticeToggle(event: Event) {
  if (event.currentTarget instanceof HTMLDetailsElement) {
    isAdvancedOpen.value = event.currentTarget.open;
  }
}

async function chooseJava(event: Event) {
  const list = event.target;
  if (!(list instanceof HTMLSelectElement)) return;
  const java = Number(list.value) || null;
  if (await save(() => ({ java }))) return;
  // The list must not say something that the app does not have
  list.value = String(options.value?.settings.java ?? "");
}

onMounted(load);
// A download can end after its dialog has closed
watch(finishedDownloads, load);
</script>

<template>
  <section class="grid gap-4 rounded-xl bg-raised p-4" :aria-labelledby="`${id}-title`">
    <div>
      <h3 :id="`${id}-title`" class="font-medium">{{ t("launch.title") }}</h3>
      <p v-if="isOn" class="text-sm text-muted">{{ t("launch.nextTime") }}</p>
    </div>
    <p v-if="error" role="alert" class="text-warn">{{ t("launch.error") }}: {{ error }}</p>

    <template v-if="options">
      <div class="grid gap-1">
        <MemoryField
          :mb="options.memory.mb"
          :min="STEP * 2"
          :max="options.totalMb"
          :step="STEP"
          :source="memorySource"
          :save="(memoryMb) => save(() => ({ memoryMb }))"
        />
        <button
          v-if="options.settings.memoryMb !== null"
          type="button"
          class="justify-self-start rounded text-sm text-muted underline hover:text-text"
          @click="save(() => ({ memoryMb: null }))"
        >
          {{ t("launch.resetMemory", { memory: gigabytes(options.defaultMemory.mb) }) }}
        </button>
      </div>

      <div class="grid gap-1">
        <label :for="`${id}-java`" class="text-sm text-muted">{{ t("launch.java") }}</label>
        <select
          :id="`${id}-java`"
          class="field"
          :value="options.settings.java ?? ''"
          @change="chooseJava"
        >
          <option value="">{{ automaticJava }}</option>
          <option v-for="java in options.installed" :key="java.major" :value="java.major">
            {{ javaText(java) }}
          </option>
        </select>
        <p v-if="options.neededJava" class="text-sm" :class="isJavaEnough ? 'text-muted' : 'text-warn'">
          {{ t("launch.neededJava", { version: options.neededJava }) }}
        </p>
        <JavaDownload v-if="!options.java" :needed="options.neededJava" />
      </div>
      <p v-if="server.log4shell === 'closed'" class="text-sm text-muted">
        {{ t("log4shell.closed", { version: server.minecraftVersion }) }}
      </p>

      <details :open="isAdvancedOpen" @toggle="noticeToggle">
        <summary class="cursor-pointer text-sm text-muted hover:text-text">
          {{ t("launch.advanced") }}
        </summary>
        <JavaOptions
          class="mt-3"
          :setup="javaSetup"
          @change="(change) => save((newest) => ({ extraArgs: change(setupOf(newest)) }))"
        />
      </details>
    </template>
  </section>
</template>
