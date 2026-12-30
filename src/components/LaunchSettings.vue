<script setup lang="ts">
import { computed, onMounted, shallowRef, useId } from "vue";
import { useI18n } from "vue-i18n";
import * as api from "../api";
import { useErrorText } from "../errors";
import { useGigabytes } from "../gigabytes";
import JavaDownload from "./JavaDownload.vue";

const { server, isOn } = defineProps<{ server: api.Server; isOn: boolean }>();
const { t } = useI18n();
const errorText = useErrorText();
const gigabytes = useGigabytes();
const id = useId();

const STEP = 512;

const options = shallowRef<api.LaunchOptions | null>(null);
const error = shallowRef<string | null>(null);
/** The value of the slider while the user moves it. */
const movingMb = shallowRef<number | null>(null);

const memoryMb = computed(() => movingMb.value ?? options.value?.memory.mb ?? 0);
const memorySource = computed(() => {
  if (!options.value || movingMb.value !== null) return "";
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
  const { settings, java } = options.value ?? {};
  return java && !settings?.java
    ? t("launch.automaticVersion", { version: java.version })
    : t("launch.automatic");
});

async function run(action: () => Promise<api.LaunchOptions>) {
  error.value = null;
  try {
    options.value = await action();
  } catch (reason) {
    error.value = errorText(reason);
  }
  movingMb.value = null;
}

function save(changes: Partial<api.LaunchSettings>) {
  if (!options.value) return;
  const settings = { ...options.value.settings, ...changes };
  void run(() => api.saveLaunchSettings(server, settings));
}

const valueOf = (event: Event) =>
  (event.target as HTMLInputElement | HTMLSelectElement).value;

const load = () => run(() => api.launchOptions(server));
onMounted(load);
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
        <div class="flex flex-wrap items-baseline justify-between gap-x-4">
          <label :for="`${id}-memory`" class="text-sm text-muted">{{ t("launch.memory") }}</label>
          <p>
            <span class="font-medium">{{ gigabytes(memoryMb) }}</span>
            <span class="ml-2 text-sm text-muted">{{ memorySource }}</span>
          </p>
        </div>
        <input
          :id="`${id}-memory`"
          type="range"
          :min="STEP * 2"
          :max="options.totalMb"
          :step="STEP"
          :value="memoryMb"
          :aria-valuetext="gigabytes(memoryMb)"
          @input="movingMb = Number(valueOf($event))"
          @change="save({ memoryMb: Number(valueOf($event)) })"
        />
        <button
          v-if="options.settings.memoryMb !== null"
          type="button"
          class="justify-self-start rounded text-sm text-muted underline hover:text-text"
          @click="save({ memoryMb: null })"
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
          @change="save({ java: Number(valueOf($event)) || null })"
        >
          <option value="">{{ automaticJava }}</option>
          <option v-for="java in options.installed" :key="java.major" :value="java.major">
            Java {{ java.version }}
          </option>
        </select>
        <p v-if="options.neededJava" class="text-sm" :class="isJavaEnough ? 'text-muted' : 'text-warn'">
          {{ t("launch.neededJava", { version: options.neededJava }) }}
        </p>
        <JavaDownload v-if="!options.java" :needed="options.neededJava" @installed="load" />
      </div>

      <details>
        <summary class="cursor-pointer text-sm text-muted hover:text-text">
          {{ t("launch.advanced") }}
        </summary>
        <div class="mt-3 grid gap-1">
          <label :for="`${id}-args`" class="text-sm text-muted">{{ t("launch.extraArgs") }}</label>
          <input
            :id="`${id}-args`"
            type="text"
            class="field font-mono text-sm"
            spellcheck="false"
            autocomplete="off"
            placeholder="-XX:+UseZGC"
            :value="options.settings.extraArgs"
            @change="save({ extraArgs: valueOf($event).trim() })"
          />
        </div>
      </details>
    </template>
  </section>
</template>
