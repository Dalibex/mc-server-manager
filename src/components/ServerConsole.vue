<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import { looksClosed, type Server, type ServerState } from "../api";
import { useErrorText } from "../errors";
import { useCommands } from "../useCommands";
import { useConsole } from "../useConsole";
import ConsoleCommands from "./ConsoleCommands.vue";
import ConsoleLog from "./ConsoleLog.vue";

const { server, state } = defineProps<{ server: Server; state: ServerState | undefined }>();
const { t } = useI18n();
const errorText = useErrorText();
const { lines, error, refresh } = useConsole(() => server);
const { sent, send, clear } = useCommands(() => server, lines);

const blocked = computed(() => {
  if (!state || looksClosed(state)) return t("console.off");
  if (state.state === "starting" && state.control === "none") return t("wait");
  return state.control === "none" ? t("console.readOnly") : null;
});

async function sendAndRefresh(command: string) {
  await send(command);
  refresh();
}
</script>

<template>
  <div class="@container flex min-h-96 flex-1 flex-col gap-3">
    <p v-if="error" role="alert" class="text-warn">{{ t("console.error") }}: {{ errorText(error) }}</p>
    <div
      class="grid min-h-0 flex-1 grid-rows-[3fr_2fr] gap-4 @3xl:grid-cols-[3fr_2fr] @3xl:grid-rows-1"
    >
      <ConsoleLog :lines="lines" :label="t('console.label', { name: server.name })" />
      <ConsoleCommands :sent="sent" :blocked="blocked" @send="sendAndRefresh" @clear="clear" />
    </div>
  </div>
</template>
