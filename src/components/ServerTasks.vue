<script setup lang="ts">
import { computed, nextTick, shallowRef, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import type { Server, Task, TaskState } from "../api";
import { useTaskTexts } from "../taskTexts";
import { useTasks } from "../useTasks";
import AppDialog from "./AppDialog.vue";
import SettingCheck from "./SettingCheck.vue";
import TaskDialog from "./TaskDialog.vue";

const { server } = defineProps<{ server: Server }>();
const emit = defineEmits<{ openBackups: [] }>();
const { t } = useI18n();
const { whenText, whatText, resultText } = useTaskTexts();
const { plan, error, save, remove, saveStartAgain } = useTasks(server);
const id = useId();
const addButton = useTemplateRef("add-button");

/** The most that the core accepts. */
const TIMES = [1, 2, 3, 4, 5];

/** The task that the dialog changes, or null for a new one. */
const edited = shallowRef<{ task: Task | null } | null>(null);
const asked = shallowRef<Task | null>(null);

const rows = computed(() =>
  (plan.value?.tasks ?? []).map((state) => {
    const title = t(`tasks.kind.${state.kind}`);
    return {
      state,
      title,
      name: `${title}, ${whenText(state)}`,
      text: `${whenText(state)}. ${whatText(state)}`,
      result: resultText(state, Date.now()),
      isBad: !state.now && state.last !== null && state.last.outcome.code !== "done",
    };
  }),
);
const backupsText = computed(() => {
  const minutes = plan.value?.backups.everyMinutes;
  return minutes ? t("tasks.backups.every", minutes) : t("tasks.backups.none");
});

/** Without how it goes, which belongs to the core. */
function taskOf({ last: _last, now: _now, ...task }: TaskState): Task {
  return task;
}

const turn = async (state: TaskState, isOn: boolean) =>
  void (await save({ ...taskOf(state), isOn }));

async function deleteAsked() {
  const task = asked.value;
  asked.value = null;
  if (!task || !(await remove(task.id))) return;
  // The button that opened the question has gone with its task
  await nextTick();
  addButton.value?.focus();
}

const turnStartAgain = async (isOn: boolean) => {
  if (plan.value) await saveStartAgain({ ...plan.value.startAgain, isOn });
};
async function chooseTimes(event: Event) {
  const list = event.target;
  if (!(list instanceof HTMLSelectElement) || !plan.value) return;
  await saveStartAgain({ ...plan.value.startAgain, times: Number(list.value) });
  // After an error, the list goes back to what is saved
  list.value = String(plan.value.startAgain.times);
}
</script>

<template>
  <section class="grid gap-5" :aria-label="t('tabs.tasks')">
    <div class="flex flex-wrap items-center gap-3">
      <button
        ref="add-button"
        type="button"
        class="btn btn-brand"
        :disabled="!plan"
        @click="edited = { task: null }"
      >
        {{ t("tasks.add") }}
      </button>
      <p class="text-sm text-muted">{{ t("tasks.needsApp") }}</p>
    </div>
    <p v-if="error" role="alert" class="break-words text-warn select-text">
      {{ t("tasks.error") }}: {{ error }}
    </p>

    <template v-if="plan">
      <p v-if="!rows.length" class="text-muted">{{ t("tasks.empty") }}</p>
      <ul v-else class="grid gap-2">
        <li
          v-for="{ state, title, name, text, result, isBad } in rows"
          :key="state.id"
          class="flex flex-wrap items-center justify-between gap-3 rounded-xl bg-raised p-4"
        >
          <div class="grid min-w-0 flex-1 basis-64 gap-1 text-muted">
            <SettingCheck
              class="wrap-anywhere"
              :is-on="state.isOn"
              :text="title"
              :note="text"
              :save="(isOn) => turn(state, isOn)"
            />
            <p
              v-if="result"
              class="pl-7 text-sm wrap-anywhere select-text"
              :class="{ 'text-warn': isBad }"
            >
              {{ result }}
            </p>
          </div>
          <div class="flex gap-2">
            <button
              type="button"
              class="btn"
              :aria-label="t('tasks.changeOne', { task: name })"
              @click="edited = { task: taskOf(state) }"
            >
              {{ t("tasks.change") }}
            </button>
            <button
              type="button"
              class="btn text-danger"
              :aria-label="t('tasks.deleteOne', { task: name })"
              @click="asked = taskOf(state)"
            >
              {{ t("tasks.delete") }}
            </button>
          </div>
        </li>
      </ul>
      <p v-if="plan.unknown" class="text-sm text-muted">{{ t("tasks.unknown", plan.unknown) }}</p>

      <div class="flex flex-wrap items-center justify-between gap-3 rounded-xl bg-raised p-4">
        <div class="min-w-0">
          <h3 class="font-medium">{{ t("tasks.backups.title") }}</h3>
          <p class="text-sm text-muted">{{ backupsText }}</p>
        </div>
        <button type="button" class="btn" @click="emit('openBackups')">
          {{ t("tasks.backups.open") }}
        </button>
      </div>

      <!-- Docker has its own option for it -->
      <div v-if="server.runtime === 'native'" class="grid gap-3 rounded-xl bg-raised p-4 text-muted">
        <SettingCheck
          :is-on="plan.startAgain.isOn"
          :text="t('tasks.startAgain.title')"
          :note="t('tasks.startAgain.text')"
          :save="turnStartAgain"
        />
        <div v-if="plan.startAgain.isOn" class="grid justify-items-start gap-1 pl-7">
          <label :for="`${id}-times`" class="text-sm">{{ t("tasks.startAgain.times") }}</label>
          <select
            :id="`${id}-times`"
            class="field text-text"
            :value="plan.startAgain.times"
            :aria-describedby="`${id}-times-text`"
            @change="chooseTimes"
          >
            <option v-for="times in TIMES" :key="times" :value="times">{{ times }}</option>
          </select>
          <p :id="`${id}-times-text`" class="text-sm">{{ t("tasks.startAgain.timesText") }}</p>
        </div>
        <p v-if="plan.hasGivenUp" role="status" class="text-sm text-warn">
          {{ t("tasks.startAgain.givenUp") }}
        </p>
      </div>
    </template>

    <TaskDialog v-if="edited" :task="edited.task" :error="error" :save="save" @close="edited = null" />
    <AppDialog v-else-if="asked" :title="t('tasks.deleteTitle')" @close="asked = null">
      <p>{{ t(`tasks.kind.${asked.kind}`) }}. {{ whenText(asked) }}. {{ whatText(asked) }}</p>
      <template #actions>
        <button type="button" class="btn" autofocus @click="asked = null">{{ t("cancel") }}</button>
        <button type="button" class="btn text-danger" @click="deleteAsked">
          {{ t("tasks.delete") }}
        </button>
      </template>
    </AppDialog>
  </section>
</template>
