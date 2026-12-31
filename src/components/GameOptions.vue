<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, useId, useTemplateRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import type { Server, ServerState } from "../api";
import { fieldsOf, GROUPS, isValid, type Field, type Group } from "../gameFields";
import { iconOf } from "../serverIcons";
import { useGameOptions } from "../useGameOptions";
import GameFile from "./GameFile.vue";
import GameOptionField from "./GameOptionField.vue";
import MotdEditor from "./MotdEditor.vue";

const { server, state } = defineProps<{ server: Server; state: ServerState | undefined }>();
const emit = defineEmits<{ changed: [] }>();
const { t } = useI18n();
const id = useId();

const isOff = computed(() => state?.state === "stopped");
const canChange = computed(() => isOff.value && server.runtime === "native" && !state?.work);
const { saved, changes, changeCount, error, isSaved, change, save, discard } = useGameOptions(
  () => server,
  () => isOff.value,
);
/** While nobody can save, the fields show what the server uses. */
const valueOf = (key: string) =>
  (canChange.value ? changes.value[key] : undefined) ?? saved.value?.[key] ?? "";

/** Why the changes have to wait. */
const waitText = computed(() => {
  if (state?.work) return t("game.waitForWork");
  return isOff.value || state?.state === "unknown" ? "" : t("game.stopToSave");
});

// The list of servers shows the port
watch(
  () => saved.value?.["server-port"],
  (_, before) => {
    if (before !== undefined) emit("changed");
  },
);

const icon = computed(() => iconOf(server));

const search = shallowRef("");
const isSearching = computed(() => search.value.trim() !== "");
const open = ref(new Set<Group>(["basic"]));
const fields = computed(() => fieldsOf(saved.value ?? {}));

function matches({ key, texts }: Field) {
  const words = search.value.trim().toLowerCase();
  const text = texts ? `${t(`game.options.${texts}`)} ${t(`game.options.${texts}-text`)}` : "";
  return `${key} ${text}`.toLowerCase().includes(words);
}

const groups = computed(() =>
  GROUPS.map((name) => ({
    name,
    fields: fields.value.filter((field) => field.group === name && matches(field)),
  })).filter(({ fields }) => fields.length),
);

function toggle(group: Group, event: Event) {
  // While the user searches, every group is open
  if (isSearching.value || !(event.target instanceof HTMLDetailsElement)) return;
  if (event.target.open) open.value.add(group);
  else open.value.delete(group);
}
/** The browser cannot show what is wrong inside a closed group. */
const showInvalid = (group: Group) => open.value.add(group);

const form = useTemplateRef("form");
/** The browser checks only the boxes on the screen, and the search can hide the wrong one. */
async function checkAndSave() {
  const wrong = fields.value.find((field) => {
    const value = changes.value[field.key];
    return value !== undefined && !isValid(field, value);
  });
  if (!wrong) return save();
  search.value = "";
  showInvalid(wrong.group);
  await nextTick();
  form.value?.reportValidity();
}
</script>

<template>
  <form
    ref="form"
    class="grid gap-4"
    :aria-labelledby="`${id}-title`"
    @submit.prevent="checkAndSave"
  >
    <div class="grid gap-3 rounded-xl bg-raised p-4">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="min-w-0 flex-1">
          <h3 :id="`${id}-title`" class="font-medium">{{ t("game.title") }}</h3>
          <p v-if="server.runtime === 'docker'" class="text-sm text-muted">{{ t("game.docker") }}</p>
          <p v-else-if="state?.state === 'unknown'" class="text-sm text-muted">
            {{ t("game.notSure") }}
          </p>
          <p v-else-if="!isOff" class="text-sm text-muted">{{ t("game.stopFirst") }}</p>
        </div>
        <GameFile v-if="saved && fields.length" :server="server" :is-off="isOff" />
      </div>
      <p v-if="error" role="alert" class="break-words text-warn select-text">
        {{ t("game.error") }}: {{ error }}
      </p>
      <p v-if="saved && !fields.length" class="text-muted">{{ t("game.empty") }}</p>
      <input
        v-else-if="saved"
        v-model="search"
        type="search"
        class="field"
        autocomplete="off"
        spellcheck="false"
        :aria-label="t('game.search')"
        :placeholder="t('game.search')"
        @keydown.enter.prevent
      />
    </div>

    <p v-if="search && !groups.length" class="text-sm text-muted">{{ t("game.noMatch") }}</p>
    <details
      v-for="group in groups"
      :key="group.name"
      class="group rounded-xl bg-raised"
      :open="isSearching || open.has(group.name)"
      @toggle="toggle(group.name, $event)"
      @invalid.capture="showInvalid(group.name)"
    >
      <summary
        class="flex cursor-pointer list-none items-center gap-3 rounded-xl p-4 font-medium hover:bg-line/40"
      >
        <svg
          viewBox="0 0 16 16"
          class="size-4 shrink-0 text-muted transition-transform group-open:rotate-90"
          aria-hidden="true"
        >
          <path d="M6 3.5 10.5 8 6 12.5" fill="none" stroke="currentColor" stroke-width="2" />
        </svg>
        <span class="flex-1">{{ t(`game.groups.${group.name}`) }}</span>
        <span class="text-sm font-normal text-muted tabular-nums">{{ group.fields.length }}</span>
      </summary>
      <fieldset class="grid gap-5 p-4 pt-1" :disabled="!canChange">
        <p v-if="group.name === 'other'" class="text-sm text-muted">{{ t("game.otherText") }}</p>
        <template v-for="field in group.fields" :key="field.key">
          <div v-if="field.control.kind === 'motd'" class="grid gap-1 pl-3.5">
            <label :for="`${id}-motd`">{{ t("game.options.motd") }}</label>
            <p class="text-sm text-muted">{{ t("game.options.motd-text") }}</p>
            <MotdEditor
              :id="`${id}-motd`"
              :model-value="valueOf(field.key)"
              :name="server.name"
              :players="`0/${valueOf('max-players') || 20}`"
              :icon="icon"
              :disabled="!canChange"
              @update:model-value="change(field.key, $event)"
            />
          </div>
          <GameOptionField
            v-else
            :model-value="valueOf(field.key)"
            :field="field"
            :is-changed="canChange && changes[field.key] !== undefined"
            @update:model-value="change(field.key, $event)"
          />
        </template>
      </fieldset>
    </details>

    <p v-if="!canChange && changeCount" role="status" class="flex flex-wrap items-center gap-3 text-warn">
      {{ t("game.pending", changeCount) }} {{ waitText }}
      <button type="button" class="btn text-sm text-text" @click="discard">
        {{ t("game.discard") }}
      </button>
    </p>
    <Transition name="rise">
      <div
        v-if="canChange && changeCount"
        class="sticky bottom-0 flex flex-wrap items-center gap-3 rounded-xl border border-line bg-panel p-3 shadow-lg"
      >
        <p class="flex-1 text-sm">{{ t("game.changes", changeCount) }}</p>
        <button type="button" class="btn" @click="discard">{{ t("game.discard") }}</button>
        <button type="submit" class="btn btn-brand">{{ t("game.save") }}</button>
      </div>
    </Transition>
    <p role="status" class="text-sm text-muted">{{ isSaved ? t("game.saved") : "" }}</p>
  </form>
</template>
