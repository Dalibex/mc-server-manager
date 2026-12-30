<script setup lang="ts">
import { computed, onMounted, shallowRef } from "vue";
import { useI18n } from "vue-i18n";
import { findJava, type JavaRelease } from "../api";
import { useErrorText } from "../errors";
import { useGigabytes } from "../gigabytes";
import { downloadedBytes, downloadJava } from "../javaDownload";

const { needed } = defineProps<{ needed: number | null }>();
const emit = defineEmits<{ installed: [] }>();
const { t } = useI18n();
const errorText = useErrorText();
const gigabytes = useGigabytes();

const release = shallowRef<JavaRelease | null>(null);
const step = shallowRef<"asking" | "ready" | "none">("asking");
const isDownloading = computed(() => downloadedBytes.value !== null);
const error = shallowRef<string | null>(null);

const size = computed(() => gigabytes((release.value?.size ?? 0) / 1024 ** 2));

async function find() {
  error.value = null;
  step.value = "asking";
  try {
    release.value = await findJava(needed);
    step.value = release.value ? "ready" : "none";
  } catch (reason) {
    error.value = errorText(reason);
  }
}

async function install() {
  error.value = null;
  try {
    await downloadJava(needed);
    emit("installed");
  } catch (reason) {
    error.value = errorText(reason);
  }
}

onMounted(find);
</script>

<template>
  <div class="grid gap-3">
    <p v-if="error" role="alert" class="break-words text-warn select-text">
      {{ t("java.error") }}: {{ error }}
    </p>
    <template v-if="release && step !== 'none'">
      <p>{{ t("java.offer", { version: release.version, size }) }}</p>
      <progress
        v-if="isDownloading"
        class="h-2 w-full"
        :max="release.size"
        :value="downloadedBytes ?? 0"
        :aria-label="t('java.downloading')"
      />
      <button
        type="button"
        class="btn btn-brand justify-self-start"
        :disabled="isDownloading"
        @click="install"
      >
        {{ t(isDownloading ? "java.downloading" : "java.download") }}
      </button>
    </template>
    <p v-else-if="step === 'none'">{{ t("java.none") }}</p>
    <button v-else-if="error" type="button" class="btn justify-self-start" @click="find">
      {{ t("java.retry") }}
    </button>
    <p v-else>{{ t("java.asking") }}</p>
  </div>
</template>
