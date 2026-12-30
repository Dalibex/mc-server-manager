<script setup lang="ts">
import { computed, onMounted, shallowRef, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import * as api from "../api";
import { useWorkErrorText } from "../errors";
import { useGigabytes } from "../gigabytes";
import AppDialog from "./AppDialog.vue";

const { server, state } = defineProps<{
  server: api.Server;
  state: api.ServerState | undefined;
}>();
const emit = defineEmits<{ changed: [] }>();
const { t, d } = useI18n();
const workErrorText = useWorkErrorText();
const gigabytes = useGigabytes();
const id = useId();

/** Minutes with players between two automatic backups. */
const PERIODS = [30, 60, 120, 240];
const KEPT = [5, 10, 20, 40];

const backups = shallowRef<api.Backup[] | null>(null);
const settings = shallowRef<api.LaunchSettings | null>(null);
const error = shallowRef<string | null>(null);
const asked = shallowRef<{ action: "restore" | "delete"; backup: api.Backup } | null>(null);

/** From the click until the state of the server shows the work. */
const isSending = shallowRef(false);
const isBusy = computed(() => isSending.value || Boolean(state?.work));
const canBackUp = computed(
  () =>
    !isBusy.value &&
    server.data !== null &&
    (state?.state === "stopped" || (state?.state === "running" && state.control !== "none")),
);
const canRestore = computed(
  () => !isBusy.value && server.data !== null && state?.state === "stopped",
);
const whyNot = computed(() => {
  if (state?.state === "running") return t("backups.noCommands");
  if (state?.state === "unknown" && state.reason.code === "hiddenJava") return t("reason.hiddenJava");
  return t("backups.notNow");
});
/** Two programs that copy at once can spoil a backup, because each one turns saving on again. */
const hasOtherProgram = computed(() =>
  (backups.value ?? []).some(({ fileName }) => !fileName.startsWith("mcsm-")),
);
const total = computed(() => (backups.value ?? []).reduce((sum, backup) => sum + backup.size, 0));

const date = (backup: api.Backup) => d(new Date(backup.modified * 1000), "long");
const size = (bytes: number) => gigabytes(bytes / 1024 ** 2);

function kind({ fileName }: api.Backup) {
  if (fileName.startsWith("mcsm-auto-")) return t("backups.kind.automatic");
  if (fileName.startsWith("mcsm-before-restore-")) return t("backups.kind.beforeRestore");
  return fileName.startsWith("mcsm-") ? t("backups.kind.manual") : t("backups.kind.other");
}

async function run(action: () => Promise<void>, blocks = true) {
  error.value = null;
  isSending.value = blocks;
  try {
    await action();
  } catch (reason) {
    error.value = workErrorText(reason);
  }
  isSending.value = false;
}

const load = () =>
  run(async () => {
    backups.value = await api.listBackups(server);
    settings.value = (await api.launchOptions(server)).settings;
  }, false);

const backUp = () =>
  run(async () => {
    await api.backUp(server);
    emit("changed");
  });

const saveSchedule = (changes: Partial<api.BackupSettings>) =>
  run(async () => {
    if (!settings.value) return;
    const next = { ...settings.value, backups: { ...settings.value.backups, ...changes } };
    settings.value = (await api.saveLaunchSettings(server, next)).settings;
  });

function confirm() {
  const answer = asked.value;
  asked.value = null;
  if (!answer) return;
  void run(async () => {
    const { fileName } = answer.backup;
    if (answer.action === "restore") {
      await api.restoreBackup(server, fileName);
      emit("changed");
    } else {
      await api.deleteBackup(server, fileName);
      await load();
    }
  });
}

const valueOf = (event: Event) => Number((event.target as HTMLSelectElement).value);

onMounted(load);
// A backup that ends changes the list
watch(
  () => Boolean(state?.work),
  (isWorking) => {
    if (!isWorking) void load();
  },
);
</script>

<template>
  <section class="grid gap-5" :aria-label="t('tabs.backups')">
    <p v-if="server.data === null" class="rounded-xl bg-raised p-4 text-muted">
      {{ t("backups.unreachable") }}
    </p>
    <template v-else>
      <div class="flex flex-wrap items-center gap-3">
        <button type="button" class="btn btn-brand" :disabled="!canBackUp" @click="backUp">
          {{ t("backups.create") }}
        </button>
        <p v-if="!isBusy && !canBackUp" class="text-sm text-muted">
          {{ whyNot }}
        </p>
      </div>
      <p v-if="error" role="alert" class="break-words text-warn select-text">{{ error }}</p>

      <div v-if="settings" class="grid gap-3 rounded-xl bg-raised p-4">
        <h3 class="font-medium">{{ t("backups.automatic") }}</h3>
        <div class="flex flex-wrap gap-4">
          <div class="grid gap-1">
            <label :for="`${id}-period`" class="text-sm text-muted">{{ t("backups.period") }}</label>
            <select
              :id="`${id}-period`"
              class="field"
              :value="settings.backups.everyMinutes ?? 0"
              @change="saveSchedule({ everyMinutes: valueOf($event) || null })"
            >
              <option :value="0">{{ t("backups.never") }}</option>
              <option v-for="minutes in PERIODS" :key="minutes" :value="minutes">
                {{ t("backups.minutes", { minutes }) }}
              </option>
            </select>
          </div>
          <div v-if="settings.backups.everyMinutes" class="grid gap-1">
            <label :for="`${id}-keep`" class="text-sm text-muted">{{ t("backups.keep") }}</label>
            <select
              :id="`${id}-keep`"
              class="field"
              :value="settings.backups.keep"
              @change="saveSchedule({ keep: valueOf($event) })"
            >
              <option v-for="number in KEPT" :key="number" :value="number">{{ number }}</option>
            </select>
          </div>
        </div>
        <p class="text-sm text-muted">{{ t("backups.automaticText") }}</p>
        <p v-if="hasOtherProgram" class="text-sm text-warn">{{ t("backups.otherProgram") }}</p>
      </div>

      <p v-if="backups && !backups.length" class="text-muted">{{ t("backups.empty") }}</p>
      <template v-else-if="backups">
        <p class="text-sm text-muted">
          {{ t("backups.total", { size: size(total) }, backups.length) }}
        </p>
        <ul class="grid gap-2">
          <li
            v-for="backup in backups"
            :key="backup.fileName"
            class="flex flex-wrap items-center justify-between gap-3 rounded-xl bg-raised p-4"
          >
            <div class="min-w-0">
              <p class="font-medium">{{ date(backup) }}</p>
              <p class="text-sm break-all text-muted">
                {{ kind(backup) }} · {{ size(backup.size) }} · {{ backup.fileName }}
              </p>
            </div>
            <div class="flex gap-2">
              <button
                type="button"
                class="btn"
                :disabled="!canRestore"
                :aria-label="t('backups.restoreOne', { date: date(backup) })"
                @click="asked = { action: 'restore', backup }"
              >
                {{ t("backups.restore") }}
              </button>
              <button
                type="button"
                class="btn text-danger"
                :disabled="isBusy"
                :aria-label="t('backups.deleteOne', { date: date(backup) })"
                @click="asked = { action: 'delete', backup }"
              >
                {{ t("backups.delete") }}
              </button>
            </div>
          </li>
        </ul>
        <p v-if="!canRestore && !isBusy" class="text-sm text-muted">
          {{ t("backups.stopToRestore") }}
        </p>
      </template>
    </template>

    <AppDialog
      v-if="asked"
      :title="t(`backups.${asked.action}Title`)"
      @close="asked = null"
    >
      <p>{{ t(`backups.${asked.action}Text`, { date: date(asked.backup) }) }}</p>
      <template #actions>
        <button type="button" class="btn" autofocus @click="asked = null">{{ t("cancel") }}</button>
        <button
          type="button"
          class="btn"
          :class="asked.action === 'restore' ? 'btn-brand' : 'text-danger'"
          @click="confirm"
        >
          {{ t(`backups.${asked.action}`) }}
        </button>
      </template>
    </AppDialog>
  </section>
</template>
