<script setup lang="ts">
import {
  computed,
  nextTick,
  onMounted,
  onUnmounted,
  shallowRef,
  useId,
  useTemplateRef,
  watch,
} from "vue";
import { useI18n } from "vue-i18n";
import { checkServerName, proposeServer, type NewServerPlan, type Proposal } from "../api";
import { useCreateErrorText } from "../errors";
import { versions } from "../gameVersions";
import { creation, creationFailure, forgetCreationFailure } from "../newServer";
import { newServerForm as form, planOf, versionOf, type NewServerForm } from "../newServerForm";
import { useAnswer } from "../useAnswer";
import MemoryField from "./MemoryField.vue";
import NewServerProgress from "./NewServerProgress.vue";
import NewServerSummary from "./NewServerSummary.vue";
import PortField from "./PortField.vue";
import VersionField from "./VersionField.vue";

/** Creates a vanilla server without Docker in the folder of the servers. */
const { folder } = defineProps<{ folder: string }>();
const emit = defineEmits<{ create: [plan: NewServerPlan, isStart: boolean] }>();
const { t } = useI18n();
const errorText = useCreateErrorText();
const id = useId();
const heading = useTemplateRef("heading");
const nameField = useTemplateRef("nameField");

const MEMORY_STEP = 512;

const proposal = shallowRef<Proposal | null>(null);
const proposalError = shallowRef<string | null>(null);
async function propose() {
  try {
    proposal.value = await proposeServer();
  } catch (reason) {
    proposalError.value = errorText(reason);
  }
}
onMounted(propose);

/** The core knows the rules for a name and the folders that are already there. */
const place = useAnswer(
  () => form.name,
  (name) =>
    checkServerName(name).then(
      (path) => ({ path, reason: null }),
      (reason: unknown) => ({ path: null, reason }),
    ),
);
/** An empty name is only a problem after a try. */
const hasTried = shallowRef(false);
const nameProblem = computed(() => {
  const reason = place.value?.reason;
  return reason && (form.name.trim() || hasTried.value) ? errorText(reason) : null;
});

const change = (changes: Partial<NewServerForm>) => void Object.assign(form, changes);
/** There is nothing to save yet, so it always goes well. */
async function chooseMemory(memoryMb: number) {
  change({ memoryMb });
  return true;
}
const plan = computed(() => planOf(form, versions.value, proposal.value));

function create(isStart: boolean) {
  hasTried.value = true;
  if (place.value?.reason) return nameField.value?.focus();
  if (plan.value) emit("create", plan.value, isStart);
}

// The button that began or cancelled it has gone, and so has its focus
watch(
  () => creation.value === null,
  async () => {
    await nextTick();
    if (document.activeElement === document.body) heading.value?.focus({ preventScroll: true });
  },
);
// The user has seen it
onUnmounted(forgetCreationFailure);
</script>

<template>
  <div class="appear flex min-h-full flex-col gap-6">
    <header>
      <h2 ref="heading" class="text-2xl font-semibold" tabindex="-1">{{ t("newServer.title") }}</h2>
      <p class="text-muted">{{ t("newServer.text") }}</p>
    </header>
    <NewServerProgress v-if="creation" :creation="creation" />
    <template v-else>
      <p
        v-if="creationFailure"
        role="alert"
        class="rounded-xl border border-warn p-4 wrap-anywhere text-warn select-text"
      >
        {{ t("newServer.failed") }}. {{ errorText(creationFailure.reason) }}
      </p>
      <p v-if="proposalError" role="alert" class="text-warn">{{ proposalError }}</p>
      <div class="grid gap-4 lg:grid-cols-[minmax(0,1fr)_19rem]">
        <div class="grid content-start gap-4">
          <div class="grid gap-1 rounded-xl bg-raised p-4">
            <label :for="`${id}-name`">{{ t("newServer.name") }}</label>
            <input
              :id="`${id}-name`"
              ref="nameField"
              v-model="form.name"
              type="text"
              class="field w-full"
              autocomplete="off"
              spellcheck="false"
              required
              :placeholder="t('newServer.namePlaceholder')"
              :aria-invalid="nameProblem !== null"
              :aria-describedby="`${id}-name-help`"
            />
            <div :id="`${id}-name-help`" class="text-sm">
              <!-- A new element, so that a screen reader says it -->
              <p v-if="nameProblem" role="alert" class="text-warn">{{ nameProblem }}</p>
              <p v-else class="text-muted">{{ t("newServer.nameHelp") }}</p>
            </div>
          </div>
          <VersionField
            class="rounded-xl bg-raised p-4"
            :form="form"
            @change="change"
          />
          <template v-if="proposal">
            <MemoryField
              class="rounded-xl bg-raised p-4"
              :mb="form.memoryMb ?? proposal.memoryMb"
              :min="MEMORY_STEP * 2"
              :max="proposal.totalMb"
              :step="MEMORY_STEP"
              :source="t(`launch.memoryFrom.${form.memoryMb === null ? 'app' : 'user'}`)"
              :save="chooseMemory"
            />
            <PortField
              class="rounded-xl bg-raised p-4"
              :model-value="form.port ?? String(proposal.port ?? '')"
              @update:model-value="(port) => change({ port })"
            />
          </template>
        </div>
        <NewServerSummary
          v-model:accepts-eula="form.acceptsEula"
          :name="form.name.trim()"
          :version="versionOf(form, versions)"
          :memory-mb="form.memoryMb ?? proposal?.memoryMb ?? null"
          :path="place?.path ?? folder"
          :is-incomplete="plan === null"
          @create="create"
        />
      </div>
    </template>
  </div>
</template>
