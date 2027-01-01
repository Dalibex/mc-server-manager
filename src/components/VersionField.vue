<script setup lang="ts">
import { computed, nextTick, onMounted, shallowRef, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import { useCreateErrorText } from "../errors";
import { isAskingVersions, loadVersions, versions, versionsFailure } from "../gameVersions";
import { versionOf, type NewServerForm } from "../newServerForm";
import { findVersions, type VersionKind } from "../versionSearch";
import ChoiceGroup from "./ChoiceGroup.vue";

/** The version of Minecraft of a new server, from the list of Mojang. */
const { form } = defineProps<{ form: NewServerForm }>();
const emit = defineEmits<{ change: [changes: Partial<NewServerForm>] }>();
const { t } = useI18n();
const errorText = useCreateErrorText();
const id = useId();
const field = useTemplateRef("field");

const chosen = computed(() => versionOf(form, versions.value));
const newest = computed(() => versions.value?.releases[0]);

/** Until the user says it, the kind of the version that they chose before. */
const chosenKind = shallowRef<VersionKind | null>(null);
const kind = computed<VersionKind>(() => {
  const isSnapshot = versions.value?.snapshots.some((version) => version === form.version);
  return chosenKind.value ?? (isSnapshot ? "snapshots" : "releases");
});
const kinds = computed(() => [
  { value: "releases" as const, text: t("newServer.releases") },
  { value: "snapshots" as const, text: t("newServer.snapshots") },
]);

const search = shallowRef("");
const found = computed(() => findVersions(versions.value?.[kind.value] ?? [], search.value));
/** The one that the user may want, when this kind has none. */
const otherKind = computed(() => {
  const other = kind.value === "releases" ? "snapshots" : "releases";
  const hasSome = findVersions(versions.value?.[other] ?? [], search.value).length > 0;
  return hasSome ? t(`newServer.${other}`) : null;
});
const countText = computed(() => {
  if (found.value.length) return t("newServer.found", found.value.length);
  return otherKind.value
    ? t("newServer.otherKind", { kind: otherKind.value })
    : t("newServer.noVersion");
});
const isProtected = computed(() =>
  versions.value?.protected.some((version) => version === chosen.value),
);

const choose = (version: string) => emit("change", { version });
function chooseFirst() {
  if (search.value.trim() && found.value.length) choose(found.value[0]);
}

onMounted(loadVersions);

async function tryAgain() {
  await loadVersions();
  await nextTick();
  // The button goes away when the versions arrive, and they are what the user wanted
  if (document.activeElement !== document.body) return;
  field.value?.querySelector<HTMLInputElement>("input[type=search]")?.focus();
}
</script>

<template>
  <div ref="field" class="grid gap-3">
    <template v-if="versions">
      <ChoiceGroup
        :label="t('version')"
        :options="kinds"
        :chosen="kind"
        @choose="(value) => (chosenKind = value)"
      />
      <input
        v-model="search"
        type="search"
        class="field w-full"
        autocomplete="off"
        spellcheck="false"
        :aria-label="t('newServer.searchVersion')"
        :placeholder="t('newServer.searchVersion')"
        :aria-describedby="`${id}-found`"
        @keydown.enter.prevent="chooseFirst"
      />
      <fieldset v-if="found.length" class="min-w-0">
        <legend class="sr-only">{{ t("newServer.versionList") }}</legend>
        <div
          class="grid max-h-44 gap-1.5 overflow-y-auto p-0.5"
          :class="
            kind === 'releases'
              ? 'grid-cols-[repeat(auto-fill,minmax(4.75rem,1fr))]'
              : 'grid-cols-[repeat(auto-fill,minmax(9.5rem,1fr))]'
          "
        >
          <label
            v-for="version in found"
            :key="version"
            class="relative cursor-pointer rounded-lg border border-line px-2 py-1.5 text-center text-sm text-muted tabular-nums transition-colors hover:border-control hover:text-text has-checked:border-brand has-checked:bg-line has-checked:text-text has-focus-visible:outline-2 has-focus-visible:outline-brand"
            :class="{ 'col-span-2': version === newest }"
          >
            <input
              type="radio"
              class="sr-only"
              :name="`${id}-version`"
              :value="version"
              :checked="version === chosen"
              @change="choose(version)"
            />
            {{ version === newest ? t("newServer.newest", { version }) : version }}
          </label>
        </div>
      </fieldset>
      <p
        :id="`${id}-found`"
        role="status"
        :class="found.length ? 'sr-only' : 'text-sm text-muted'"
      >
        {{ countText }}
      </p>
      <p v-if="kind === 'snapshots'" class="text-sm text-muted">
        {{ t("newServer.snapshotNote") }}
      </p>
      <!-- It is always there, so that a screen reader says what changes -->
      <div role="status" :class="{ 'sr-only': !isProtected }">
        <p v-if="isProtected" class="text-sm text-muted">
          {{ t("log4shell.closed", { version: chosen }) }}
        </p>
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
