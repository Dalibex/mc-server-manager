<script setup lang="ts">
import { computed, onMounted, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { findJava, type JavaRelease } from "../api";
import { useErrorText } from "../errors";
import { useGigabytes } from "../gigabytes";
import {
  downloadedBytes,
  downloadFailure,
  downloadJava,
  finishedDownloads,
} from "../javaDownload";

const { needed } = defineProps<{ needed: number | null }>();
const emit = defineEmits<{ installed: [] }>();
const { t } = useI18n();
const errorText = useErrorText();
const gigabytes = useGigabytes();

const release = shallowRef<JavaRelease | null>(null);
const step = shallowRef<"asking" | "ready" | "none">("asking");
const isDownloading = computed(() => downloadedBytes.value !== null);
const findError = shallowRef<string | null>(null);
/** The download can be from another dialog, which has closed. */
const error = computed(() => {
  const failure = downloadFailure(needed);
  return findError.value ?? (failure === null ? null : errorText(failure));
});

const size = computed(() => gigabytes((release.value?.size ?? 0) / 1024 ** 2));

async function find() {
  findError.value = null;
  step.value = "asking";
  try {
    release.value = await findJava(needed);
    step.value = release.value ? "ready" : "none";
  } catch (reason) {
    findError.value = errorText(reason);
  }
}

onMounted(find);
watch(finishedDownloads, () => emit("installed"));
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
        @click="downloadJava(needed)"
      >
        {{ t(isDownloading ? "java.downloading" : "java.download") }}
      </button>
    </template>
    <p v-else-if="step === 'none'">{{ t("java.none") }}</p>
    <button v-else-if="findError" type="button" class="btn justify-self-start" @click="find">
      {{ t("java.retry") }}
    </button>
    <p v-else>{{ t("java.asking") }}</p>
  </div>
</template>
