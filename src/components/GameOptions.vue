<script setup lang="ts">
import { computed, onMounted, ref, shallowRef, useId, watch } from "vue";
import { useI18n } from "vue-i18n";
import {
  changeGameOptions,
  gameOptions,
  type GameOptions,
  type Server,
  type ServerState,
} from "../api";
import { useErrorText } from "../errors";

const { server, state } = defineProps<{ server: Server; state: ServerState | undefined }>();
const emit = defineEmits<{ changed: [] }>();
const { t } = useI18n();
const errorText = useErrorText();
const id = useId();

const NUMBERS = {
  "server-port": [1, 65535],
  "max-players": [1, 10000],
  "view-distance": [2, 32],
  "simulation-distance": [2, 32],
} as const;
const CHOICES = {
  difficulty: ["peaceful", "easy", "normal", "hard"],
  gamemode: ["survival", "creative", "adventure", "spectator"],
} as const;
const SWITCHES = ["pvp", "online-mode", "allow-flight", "enable-command-block"] as const;

const saved = shallowRef<GameOptions | null>(null);
/** What the user has written, before it is saved. */
const draft = ref<GameOptions>({});
const error = shallowRef<string | null>(null);
const isSaved = shallowRef(false);

const isOff = computed(() => state?.state === "stopped");
const canChange = computed(() => isOff.value && server.runtime === "native" && !state?.work);
const has = (key: string) => saved.value?.[key] !== undefined;
const numbers = computed(() =>
  Object.entries(NUMBERS).flatMap(([key, [min, max]]) => (has(key) ? [{ key, min, max }] : [])),
);
const choices = computed(() =>
  Object.entries(CHOICES).flatMap(([key, names]) => {
    if (!has(key)) return [];
    // Before Minecraft 1.14, the file has the position in the list
    const isOld = /^\d$/.test(saved.value?.[key] ?? "");
    const options = names.map((name, index) => ({
      value: isOld ? String(index) : name,
      text: t(`game.${key}Names.${name}`),
    }));
    return [{ key, options }];
  }),
);
const switches = computed(() => SWITCHES.filter(has));
const changes = computed(() => {
  const changed = Object.entries(draft.value).filter(
    ([key, value]) => saved.value?.[key] !== String(value),
  );
  return Object.fromEntries(changed.map(([key, value]) => [key, String(value)]));
});
const hasChanges = computed(() => Object.keys(changes.value).length > 0);

async function load() {
  saved.value = await gameOptions(server);
  draft.value = { ...saved.value };
}

async function run(action: () => Promise<void>) {
  error.value = null;
  isSaved.value = false;
  try {
    await action();
  } catch (reason) {
    error.value = errorText(reason);
  }
}

const save = () =>
  run(async () => {
    await changeGameOptions(server, changes.value);
    await load();
    isSaved.value = true;
    emit("changed");
  });

onMounted(() => run(load));
// The server writes its file when it starts
watch(isOff, () => run(load));
</script>

<template>
  <form
    class="grid gap-4 rounded-xl bg-raised p-4"
    :aria-labelledby="`${id}-title`"
    @submit.prevent="save"
  >
    <div>
      <h3 :id="`${id}-title`" class="font-medium">{{ t("game.title") }}</h3>
      <p v-if="server.runtime === 'docker'" class="text-sm text-muted">{{ t("game.docker") }}</p>
      <p v-else-if="state?.state === 'unknown'" class="text-sm text-muted">
        {{ t("game.notSure") }}
      </p>
      <p v-else-if="!isOff" class="text-sm text-muted">{{ t("game.stopFirst") }}</p>
    </div>
    <p v-if="error" role="alert" class="break-words text-warn select-text">
      {{ t("game.error") }}: {{ error }}
    </p>
    <p v-if="saved && !Object.keys(saved).length" class="text-muted">{{ t("game.empty") }}</p>

    <fieldset v-else-if="saved" class="grid gap-4" :disabled="!canChange">
      <div v-if="has('motd')" class="grid gap-1">
        <label :for="`${id}-motd`" class="text-sm text-muted">{{ t("game.motd") }}</label>
        <input :id="`${id}-motd`" v-model="draft.motd" type="text" class="field" maxlength="120" />
      </div>
      <div class="grid gap-4 sm:grid-cols-2">
        <div v-for="{ key, min, max } in numbers" :key="key" class="grid gap-1">
          <label :for="`${id}-${key}`" class="text-sm text-muted">{{ t(`game.${key}`) }}</label>
          <input
            :id="`${id}-${key}`"
            v-model="draft[key]"
            type="number"
            class="field"
            required
            :min="min"
            :max="max"
          />
        </div>
        <div v-for="{ key, options } in choices" :key="key" class="grid gap-1">
          <label :for="`${id}-${key}`" class="text-sm text-muted">{{ t(`game.${key}`) }}</label>
          <select :id="`${id}-${key}`" v-model="draft[key]" class="field">
            <option v-for="option in options" :key="option.value" :value="option.value">
              {{ option.text }}
            </option>
          </select>
        </div>
      </div>
      <div v-for="key in switches" :key="key" class="flex items-start gap-3">
        <input
          :id="`${id}-${key}`"
          type="checkbox"
          class="mt-1 size-4"
          :checked="draft[key] === 'true'"
          :aria-describedby="`${id}-${key}-text`"
          @change="draft[key] = String(($event.target as HTMLInputElement).checked)"
        />
        <div>
          <label :for="`${id}-${key}`">{{ t(`game.${key}`) }}</label>
          <p :id="`${id}-${key}-text`" class="text-sm text-muted">{{ t(`game.${key}-text`) }}</p>
        </div>
      </div>
      <div v-if="canChange" class="flex flex-wrap items-center gap-3">
        <button type="submit" class="btn btn-brand" :disabled="!hasChanges">
          {{ t("game.save") }}
        </button>
        <p role="status" class="text-sm text-muted">{{ isSaved ? t("game.saved") : "" }}</p>
      </div>
    </fieldset>
  </form>
</template>
