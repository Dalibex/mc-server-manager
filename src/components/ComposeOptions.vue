<script setup lang="ts">
import { computed, shallowRef, useId } from "vue";
import { useI18n } from "vue-i18n";
import type { ComposeOption, Server, ServerState } from "../api";
import { DEFAULT_KIND, DEFAULT_VERSION, type ComposeField } from "../composeFields";
import { useComposeOptions } from "../useComposeOptions";
import ComposeFields from "./ComposeFields.vue";
import GameFile from "./GameFile.vue";
import OptionChanges from "./OptionChanges.vue";

/** The options of a server with Docker, in its Compose file. */
const { server, state } = defineProps<{ server: Server; state: ServerState | undefined }>();
const { t } = useI18n();
const id = useId();

const isOff = computed(() => state?.state === "stopped");
const canChange = computed(() => isOff.value && !state?.work);
const { all, basic, advanced, changes, changeCount, error, isSaved, change, save, discard } =
  useComposeOptions(
    () => server,
    () => isOff.value,
  );

/** Why the app cannot change anything, if the reason is the same for all. One text is enough then. */
const blockedBy = computed(() => {
  const codes = Object.values(all.value?.options ?? {}).map((option) => option?.obstacle?.code);
  const [code] = codes;
  const isWhole = code === "shape" || code === "elsewhere";
  return isWhole && codes.every((other) => other === code) ? code : null;
});
/** Without a change to make, only the values that are there say something. */
const shown = computed(() => {
  const inFile = (fields: readonly ComposeField[]) =>
    blockedBy.value ? fields.filter(({ value }) => value) : fields;
  return { basic: inFile(basic.value), advanced: inFile(advanced.value) };
});
const players = computed(() => {
  const field = basic.value.find(({ key }) => key === "MAX_PLAYERS");
  return (canChange.value && changes.value.MAX_PLAYERS) || field?.value || "20";
});

function factOf({ value, obstacle }: ComposeOption, usual: string) {
  if (value !== null) return value;
  return obstacle ? t("unknown") : `${usual} · ${t("docker.origin.image")}`;
}
const facts = computed(() =>
  all.value
    ? [
        { label: t("type"), value: factOf(all.value.kind, DEFAULT_KIND) },
        { label: t("version"), value: factOf(all.value.version, DEFAULT_VERSION) },
      ]
    : [],
);

const isAdvancedOpen = shallowRef(false);
function noticeToggle(event: Event) {
  if (event.currentTarget instanceof HTMLDetailsElement) {
    isAdvancedOpen.value = event.currentTarget.open;
  }
}
</script>

<template>
  <form class="grid grid-cols-[minmax(0,1fr)] gap-4" :aria-labelledby="`${id}-title`" @submit.prevent="save">
    <div class="grid gap-3 rounded-xl bg-raised p-4">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="min-w-0 flex-1">
          <h3 :id="`${id}-title`" class="font-medium">{{ t("docker.title") }}</h3>
          <p class="text-sm text-muted">{{ t("docker.text") }}</p>
          <p class="text-sm text-muted">{{ t("docker.applies") }}</p>
          <p v-if="state?.state === 'unknown'" class="text-sm text-muted">{{ t("game.notSure") }}</p>
          <p v-else-if="!isOff" class="text-sm text-muted">{{ t("game.stopFirst") }}</p>
        </div>
        <GameFile :server="server" :is-off="isOff" file="compose" />
      </div>
      <p v-if="error" role="alert" class="break-words text-warn select-text">
        {{ t("game.error") }}: {{ error }}
      </p>
      <p v-if="blockedBy" class="text-warn">{{ t(`docker.blocked.${blockedBy}`) }}</p>
      <template v-if="facts.length">
        <dl class="grid gap-3 sm:grid-cols-2">
          <div v-for="fact in facts" :key="fact.label" class="min-w-0">
            <dt class="text-sm text-muted">{{ fact.label }}</dt>
            <dd class="font-medium wrap-anywhere select-text">{{ fact.value }}</dd>
          </div>
        </dl>
        <p class="text-sm text-muted">{{ t("docker.onlyShown") }}</p>
      </template>
    </div>

    <ComposeFields
      v-if="shown.basic.length"
      class="rounded-xl bg-raised p-4"
      :server="server"
      :fields="shown.basic"
      :changes="changes"
      :can-change="canChange"
      :players="players"
      :is-explained="blockedBy !== null"
      @change="change"
    />
    <!-- The browser cannot show what is wrong inside a closed section -->
    <details
      v-if="shown.advanced.length"
      class="group rounded-xl bg-raised"
      :open="isAdvancedOpen"
      @toggle="noticeToggle"
      @invalid.capture="isAdvancedOpen = true"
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
        {{ t("launch.advanced") }}
      </summary>
      <ComposeFields
        class="p-4 pt-1"
        :server="server"
        :fields="shown.advanced"
        :changes="changes"
        :can-change="canChange"
        :players="players"
        :is-explained="blockedBy !== null"
        @change="change"
      />
    </details>

    <OptionChanges
      :state="state"
      :count="changeCount"
      :can-change="canChange"
      :is-saved="isSaved"
      @discard="discard"
    />
  </form>
</template>
