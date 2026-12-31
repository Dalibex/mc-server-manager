<script setup lang="ts">
import { computed, onMounted, shallowRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import * as api from "../api";
import { useWorkErrorText } from "../errors";
import { useGigabytes } from "../gigabytes";
import { changeLaunchSettings, readLaunchOptions, saveFailure } from "../launchSettings";
import AppDialog from "./AppDialog.vue";
import NumberChoice from "./NumberChoice.vue";

const { server, state } = defineProps<{
  server: api.Server;
  state: api.ServerState | undefined;
}>();
const emit = defineEmits<{ changed: [] }>();
const { t, d } = useI18n();
const workErrorText = useWorkErrorText();
const gigabytes = useGigabytes();

/** Minutes with players between two automatic backups. */
const PERIODS = [30, 60, 120, 240];
const KEPT = [5, 10, 20, 40];
/** A backup that fails waits five minutes, so a shorter period would never rest. */
const PERIOD_LIMITS = { min: 5, max: 24 * 60 };
const KEPT_LIMITS = { min: 1, max: 200 };
const periods = computed(() => [
  { value: 0, text: t("backups.never") },
  ...PERIODS.map((minutes) => ({ value: minutes, text: t("backups.minutes", { minutes }) })),
]);
const kept = KEPT.map((number) => ({ value: number, text: String(number) }));

const backups = shallowRef<api.Backup[] | null>(null);
const settings = shallowRef<api.LaunchSettings | null>(null);
/** A save can fail after the user has gone to another part of the window. */
const failure = saveFailure(server, "backups");
const error = shallowRef(failure === undefined ? null : workErrorText(failure));
const asked = shallowRef<{ action: "restore" | "delete"; backup: api.Backup } | null>(null);
const isAskingToBackUp = shallowRef(false);

/** The actions from their click until the state of the server shows the work. */
const sending = shallowRef(0);
const isBusy = computed(() => sending.value > 0 || Boolean(state?.work));
const canBackUp = computed(
  () =>
    !isBusy.value &&
    server.data !== null &&
    (state?.state === "stopped" || (state?.state === "running" && state.control !== "none")),
);
/** The container cannot run, but it can start by itself when Docker opens. */
const isDockerClosed = computed(
  () => state?.state === "stopped" && state.reason?.code === "dockerStopped",
);
const canRestore = computed(
  () =>
    !isBusy.value &&
    server.data !== null &&
    state?.state === "stopped" &&
    !isDockerClosed.value,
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

/** The next one will need about the same room. The ones of another program can have other files. */
const newest = computed(() => {
  const all = backups.value ?? [];
  return all.find(({ fileName }) => fileName.startsWith("mcsm-")) ?? all[0];
});
const needed = computed(() =>
  newest.value && settings.value ? newest.value.size * settings.value.backups.keep : null,
);

const date = (backup: api.Backup) => d(new Date(backup.modified * 1000), "long");
const size = (bytes: number) => gigabytes(bytes / 1024 ** 2);

function kind({ fileName }: api.Backup) {
  if (fileName.startsWith("mcsm-auto-")) return t("backups.kind.automatic");
  if (fileName.startsWith("mcsm-before-restore-")) return t("backups.kind.beforeRestore");
  return fileName.startsWith("mcsm-") ? t("backups.kind.manual") : t("backups.kind.other");
}

/** Returns whether it went well. */
async function run(action: () => Promise<void>) {
  error.value = null;
  sending.value++;
  let isGood = true;
  try {
    await action();
  } catch (reason) {
    error.value = workErrorText(reason);
    isGood = false;
  }
  sending.value--;
  return isGood;
}

/** It also runs by itself, so it does not touch the error of what the user did. */
async function load() {
  try {
    backups.value = await api.listBackups(server);
    settings.value = (await readLaunchOptions(server)).settings;
  } catch (reason) {
    error.value ??= workErrorText(reason);
  }
}

function backUp() {
  isAskingToBackUp.value = false;
  void run(async () => {
    await api.backUp(server);
    emit("changed");
  });
}

const saveSchedule = (changes: Partial<api.BackupSettings>) =>
  run(async () => {
    const change = ({ settings: newest }: api.LaunchOptions) => ({
      backups: { ...newest.backups, ...changes },
    });
    const saved = await changeLaunchSettings(server, change, "backups");
    settings.value = saved.settings;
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
        <button type="button" class="btn btn-brand" :disabled="!canBackUp" @click="isAskingToBackUp = true">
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
          <NumberChoice
            :value="settings.backups.everyMinutes ?? 0"
            :usual="periods"
            v-bind="PERIOD_LIMITS"
            :label="t('backups.period')"
            :custom="t('backups.customPeriod')"
            :unit="t('backups.minutesOfPlay')"
            :save="(minutes) => saveSchedule({ everyMinutes: minutes || null })"
          />
          <NumberChoice
            :value="settings.backups.keep"
            :usual="kept"
            v-bind="KEPT_LIMITS"
            :label="t('backups.keep')"
            :custom="t('backups.customNumber')"
            :unit="t('backups.copies')"
            :save="(keep) => saveSchedule({ keep })"
          />
        </div>
        <p v-if="settings.backups.everyMinutes && needed" class="text-sm">
          {{ t("backups.needed", { size: size(needed) }, settings.backups.keep) }}
        </p>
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
          {{ t(isDockerClosed ? "backups.openDockerToRestore" : "backups.stopToRestore") }}
        </p>
      </template>
    </template>

    <AppDialog
      v-if="isAskingToBackUp"
      :title="t('backups.createTitle', { name: server.name })"
      @close="isAskingToBackUp = false"
    >
      <p>{{ t("backups.createText") }}</p>
      <p class="font-medium text-text">
        <template v-if="newest">{{ t("backups.createSize", { size: size(newest.size) }) }}</template>
        <template v-else-if="backups">{{ t("backups.createFirst") }}</template>
      </p>
      <p v-if="isDockerClosed" class="text-warn">{{ t("backups.keepDockerClosed") }}</p>
      <template #actions>
        <button type="button" class="btn" autofocus @click="isAskingToBackUp = false">
          {{ t("cancel") }}
        </button>
        <button type="button" class="btn btn-brand" :disabled="!canBackUp" @click="backUp">
          {{ t("backups.createAction") }}
        </button>
      </template>
    </AppDialog>
    <AppDialog
      v-else-if="asked"
      :title="t(`backups.${asked.action}Title`, { name: server.name })"
      @close="asked = null"
    >
      <p>{{ t(`backups.${asked.action}Text`, { date: date(asked.backup) }) }}</p>
      <div v-if="asked.action === 'restore'" class="grid gap-1 border-l-2 border-brand pl-3">
        <p class="font-medium text-text">{{ t("backups.savedFirst") }}</p>
        <p class="text-sm">
          {{ t("backups.savedFirstText", { size: size((newest ?? asked.backup).size) }) }}
        </p>
      </div>
      <template #actions>
        <button type="button" class="btn" autofocus @click="asked = null">{{ t("cancel") }}</button>
        <button
          type="button"
          class="btn"
          :class="asked.action === 'restore' ? 'btn-brand' : 'text-danger'"
          :disabled="asked.action === 'restore' ? !canRestore : isBusy"
          @click="confirm"
        >
          {{ t(asked.action === "restore" ? "backups.saveAndRestore" : "backups.delete") }}
        </button>
      </template>
    </AppDialog>
  </section>
</template>
