<script setup lang="ts">
import { computed, nextTick, reactive, shallowRef, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import type { Task } from "../api";
import { draftOf, LONGEST, problemsOf, taskOf, WARNINGS } from "../taskDraft";
import { ALL_DAYS } from "../taskTexts";
import AppDialog from "./AppDialog.vue";
import ChoiceGroup from "./ChoiceGroup.vue";
import SettingCheck from "./SettingCheck.vue";

const { task, save } = defineProps<{
  /** Without one, the user adds it. */
  task: Task | null;
  /** Why the last save failed. */
  error: string | null;
  /** Returns whether it went well. */
  save: (task: Task) => Promise<boolean>;
}>();
const emit = defineEmits<{ close: [] }>();
const { t, locale } = useI18n();
const id = useId();
const form = useTemplateRef("form");

// Each opening has its own copy, so the list does not change until the save
const draft = reactive(draftOf(task));
const isSaving = shallowRef(false);
const hasFailed = shallowRef(false);
/** The user has tried to save, so the form says what is missing. */
const isChecked = shallowRef(false);
const problems = computed(() => (isChecked.value ? problemsOf(draft) : []));

const kinds = computed(() =>
  (["restart", "message", "command"] as const).map((value) => ({
    value,
    text: t(`tasks.kind.${value}`),
  })),
);
const days = computed(() => {
  const format = (weekday: "short" | "long") => {
    const { format } = new Intl.DateTimeFormat(locale.value, { weekday });
    // That year began on a Monday
    return (day: number) => format(new Date(2024, 0, day));
  };
  const [short, long] = [format("short"), format("long")];
  return ALL_DAYS.map((day) => ({ day, short: short(day), long: long(day) }));
});
const isSurprise = computed(() => !draft.warnMinutes && !draft.waitsForPlayers);

async function submit() {
  if (isSaving.value) return;
  isChecked.value = true;
  hasFailed.value = false;
  if (problems.value.length) {
    await nextTick();
    form.value?.querySelector<HTMLElement>("[data-wrong=true]")?.focus();
    return;
  }
  isSaving.value = true;
  hasFailed.value = !(await save(taskOf(draft, task)));
  isSaving.value = false;
  if (!hasFailed.value) emit("close");
}
</script>

<template>
  <AppDialog :title="t(task ? 'tasks.form.change' : 'tasks.form.add')" @close="emit('close')">
    <form :id="`${id}-form`" ref="form" class="mt-3 grid gap-5" novalidate @submit.prevent="submit">
      <ChoiceGroup
        :chosen="draft.kind"
        :label="t('tasks.kind.label')"
        :options="kinds"
        @choose="draft.kind = $event"
      />

      <fieldset class="grid gap-1" :aria-describedby="`${id}-days`">
        <legend class="mb-1 text-text">{{ t("tasks.form.days") }}</legend>
        <div class="flex flex-wrap gap-1">
          <label
            v-for="{ day, short, long } in days"
            :key="day"
            class="cursor-pointer rounded-lg border border-control bg-base px-3 py-1.5 text-sm text-muted transition-colors hover:text-text has-checked:border-brand has-checked:bg-line has-checked:text-text has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-brand"
          >
            <input
              v-model="draft.days"
              type="checkbox"
              class="sr-only"
              :value="day"
              :aria-label="long"
              :data-wrong="problems.includes('days')"
            />
            <span aria-hidden="true">{{ short }}</span>
          </label>
        </div>
        <div :id="`${id}-days`">
          <p v-if="problems.includes('days')" role="alert" class="text-sm text-warn">
            {{ t("tasks.form.noDays") }}
          </p>
        </div>
      </fieldset>

      <div class="grid justify-items-start gap-1">
        <label :for="`${id}-time`" class="text-text">{{ t("tasks.form.hour") }}</label>
        <input
          :id="`${id}-time`"
          v-model="draft.time"
          type="time"
          class="field text-text tabular-nums"
          required
          :aria-invalid="problems.includes('time')"
          :aria-describedby="`${id}-time-help`"
          :data-wrong="problems.includes('time')"
        />
        <div :id="`${id}-time-help`">
          <p v-if="problems.includes('time')" role="alert" class="text-sm text-warn">
            {{ t("tasks.form.noHour") }}
          </p>
        </div>
      </div>

      <template v-if="draft.kind === 'restart'">
        <div class="grid justify-items-start gap-1">
          <label :for="`${id}-warn`" class="text-text">{{ t("tasks.form.warn") }}</label>
          <select :id="`${id}-warn`" v-model="draft.warnMinutes" class="field text-text">
            <option v-for="minutes in WARNINGS" :key="minutes" :value="minutes">
              {{ minutes ? t("tasks.form.before", { minutes }) : t("tasks.form.noWarning") }}
            </option>
          </select>
        </div>
        <SettingCheck
          :is-on="draft.waitsForPlayers"
          :text="t('tasks.form.wait')"
          :note="t('tasks.form.waitText')"
          :save="async (isOn) => void (draft.waitsForPlayers = isOn)"
        />
        <p v-if="isSurprise" role="status" class="text-sm text-warn">
          {{ t("tasks.form.surprise") }}
        </p>
      </template>

      <div v-else-if="draft.kind === 'message'" class="grid gap-1">
        <label :for="`${id}-text`" class="text-text">{{ t("tasks.form.text") }}</label>
        <input
          :id="`${id}-text`"
          v-model="draft.text"
          type="text"
          class="field w-full text-text"
          autocomplete="off"
          required
          :maxlength="LONGEST.message"
          :aria-invalid="problems.includes('text')"
          :aria-describedby="`${id}-text-help`"
          :data-wrong="problems.includes('text')"
        />
        <div :id="`${id}-text-help`">
          <p v-if="problems.includes('text')" role="alert" class="text-sm text-warn">
            {{ t("tasks.form.noText") }}
          </p>
        </div>
      </div>

      <div v-else class="grid gap-1">
        <label :for="`${id}-command`" class="text-text">{{ t("tasks.form.command") }}</label>
        <input
          :id="`${id}-command`"
          v-model="draft.command"
          type="text"
          class="field w-full font-mono text-text"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          required
          :maxlength="LONGEST.command"
          :aria-invalid="problems.includes('command')"
          :aria-describedby="`${id}-command-help`"
          :data-wrong="problems.includes('command')"
        />
        <div :id="`${id}-command-help`" class="text-sm">
          <p v-if="problems.includes('command')" role="alert" class="text-warn">
            {{ t("tasks.form.badCommand") }}
          </p>
          <p v-else>{{ t("tasks.form.commandHelp") }}</p>
        </div>
      </div>

      <p v-if="hasFailed && error" role="alert" class="text-warn select-text">
        {{ t("tasks.error") }}: {{ error }}
      </p>
    </form>
    <template #actions>
      <button type="button" class="btn" @click="emit('close')">{{ t("cancel") }}</button>
      <button
        type="submit"
        class="btn btn-brand"
        :form="`${id}-form`"
        :aria-disabled="isSaving"
      >
        {{ t("tasks.form.save") }}
      </button>
    </template>
  </AppDialog>
</template>
