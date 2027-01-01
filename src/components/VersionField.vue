<script setup lang="ts">
import { computed, nextTick, onMounted, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import { useCreateErrorText } from "../errors";
import { isAskingVersions, loadVersions, versions, versionsFailure } from "../gameVersions";
import { versionOf, type NewServerForm } from "../newServerForm";
import ChoiceGroup from "./ChoiceGroup.vue";

/** The version of Minecraft of a new server: one of the two that most people want, or any other one
 * of the list of Mojang. */
const { form } = defineProps<{ form: NewServerForm }>();
const emit = defineEmits<{ change: [changes: Partial<NewServerForm>] }>();
const { t } = useI18n();
const errorText = useCreateErrorText();
const id = useId();
const field = useTemplateRef("field");

const options = computed(() => {
  if (!versions.value) return [];
  const { newest, previous } = versions.value;
  return [
    { value: "newest" as const, text: t("newServer.newest", { version: newest }) },
    ...(previous ? [{ value: "previous" as const, text: previous }] : []),
    { value: "other" as const, text: t("newServer.otherVersion") },
  ];
});

function chooseOther(event: Event) {
  if (event.target instanceof HTMLSelectElement) emit("change", { other: event.target.value });
}

onMounted(loadVersions);

async function tryAgain() {
  await loadVersions();
  await nextTick();
  // The button goes away when the versions arrive, and they are what the user wanted
  if (document.activeElement !== document.body) return;
  field.value?.querySelector<HTMLInputElement>("input:checked")?.focus();
}
</script>

<template>
  <div ref="field" class="grid gap-3">
    <template v-if="versions">
      <ChoiceGroup
        :label="t('version')"
        :options="options"
        :chosen="form.choice"
        @choose="(choice) => emit('change', { choice })"
      />
      <div v-if="form.choice === 'other'" class="appear grid gap-1">
        <label :for="`${id}-list`" class="text-sm text-muted">{{ t("newServer.versionList") }}</label>
        <select
          :id="`${id}-list`"
          class="field"
          :value="versionOf(form, versions)"
          :aria-describedby="`${id}-old`"
          @change="chooseOther"
        >
          <option v-for="version in versions.all" :key="version" :value="version">
            {{ version }}
          </option>
        </select>
        <p :id="`${id}-old`" class="text-sm text-muted">{{ t("newServer.oldVersions") }}</p>
      </div>
    </template>
    <template v-else>
      <p>{{ t("version") }}</p>
      <p v-if="isAskingVersions" role="status" class="text-sm text-muted">
        {{ t("newServer.askingVersions") }}
      </p>
      <p
        v-else-if="versionsFailure"
        role="alert"
        class="wrap-anywhere text-warn select-text"
      >
        {{ errorText(versionsFailure.reason) }}
      </p>
      <!-- It keeps the focus while the app asks again -->
      <button
        v-if="versionsFailure"
        type="button"
        class="btn justify-self-start"
        :aria-disabled="isAskingVersions"
        @click="tryAgain"
      >
        {{ t("java.retry") }}
      </button>
    </template>
  </div>
</template>
