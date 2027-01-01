<script setup lang="ts">
import { useId } from "vue";
import { useI18n } from "vue-i18n";
import type { GameOptions, Obstacle, Server } from "../api";
import type { ComposeField } from "../composeFields";
import { iconOf } from "../serverIcons";
import GameOptionField from "./GameOptionField.vue";
import MotdEditor from "./MotdEditor.vue";

/** Some options of a Compose file. The ones that the app cannot change only show their value. */
const { changes, canChange } = defineProps<{
  server: Server;
  fields: readonly ComposeField[];
  changes: GameOptions;
  canChange: boolean;
  /** The most players that fit, for the preview of the message. */
  players: string;
  /** The page has already said why the app cannot change any of them. */
  isExplained: boolean;
}>();
const emit = defineEmits<{ change: [key: string, value: string] }>();
const { t } = useI18n();
const id = useId();

/** While nobody can save, the fields show what the server uses. */
const changeOf = (key: string) => (canChange ? changes[key] : undefined);

/** Where the value of a field comes from, if it is not in the file. */
function noteOf({ key, origin }: ComposeField) {
  if (origin === "file" || changeOf(key) !== undefined) return undefined;
  return origin === "server" ? t("docker.notInFile") : t("docker.default");
}
/** Why the app does not change it. */
const reasonOf = (obstacle: Obstacle) =>
  t(`docker.obstacle.${obstacle.code}`, { name: "detail" in obstacle ? obstacle.detail : "" });
</script>

<template>
  <fieldset class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-5" :disabled="!canChange">
    <template v-for="field in fields" :key="field.key">
      <div v-if="field.obstacle" class="pl-3.5">
        <p>{{ t(`game.options.${field.texts}`) }}</p>
        <p v-if="!isExplained" class="text-sm text-warn">{{ reasonOf(field.obstacle) }}</p>
        <p class="font-mono text-xs wrap-anywhere whitespace-pre-wrap text-muted select-text">{{
          field.value ? `${field.key}: ${field.value}` : field.key
        }}</p>
      </div>
      <div
        v-else-if="field.control.kind === 'motd'"
        class="grid grid-cols-[minmax(0,1fr)] gap-1 border-l-2 pl-3 transition-colors"
        :class="changeOf(field.key) === undefined ? 'border-transparent' : 'border-brand'"
      >
        <label :for="`${id}-motd`">{{ t("game.options.motd") }}</label>
        <p :id="`${id}-motd-text`" class="text-sm text-muted">{{ t("game.options.motd-text") }}</p>
        <p class="text-xs text-muted">
          <span class="font-mono select-text">{{ field.key }}</span>
          <template v-if="noteOf(field)">
            · <span :id="`${id}-motd-note`">{{ noteOf(field) }}</span>
          </template>
        </p>
        <MotdEditor
          :id="`${id}-motd`"
          :described-by="noteOf(field) ? `${id}-motd-text ${id}-motd-note` : `${id}-motd-text`"
          :model-value="changeOf(field.key) ?? field.value"
          :name="server.name"
          :players="`0/${players}`"
          :icon="iconOf(server)"
          :disabled="!canChange"
          @update:model-value="emit('change', field.key, $event)"
        />
      </div>
      <GameOptionField
        v-else
        :model-value="changeOf(field.key) ?? field.value"
        :field="field"
        :is-changed="changeOf(field.key) !== undefined"
        :note="noteOf(field)"
        @update:model-value="emit('change', field.key, $event)"
      />
    </template>
  </fieldset>
</template>
