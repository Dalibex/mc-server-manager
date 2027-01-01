<script setup lang="ts">
import { computed } from "vue";
import { useI18n } from "vue-i18n";
import type { Server, StartProblem, StartRequest } from "../api";
import { EULA } from "../eula";
import { useGigabytes } from "../gigabytes";
import AppDialog from "./AppDialog.vue";
import JavaDownload from "./JavaDownload.vue";

const { server, servers, problem } = defineProps<{
  server: Server;
  servers: Server[];
  problem: StartProblem;
}>();
const emit = defineEmits<{
  close: [];
  retry: [changes: StartRequest];
  acceptEula: [];
  stopOther: [];
}>();
const { t } = useI18n();
const gigabytes = useGigabytes();

const other = computed(() =>
  problem.kind === "portInUse"
    ? servers.find((candidate) => candidate.path === problem.server)
    : undefined,
);

const nameOf = (path: string) =>
  servers.find((candidate) => candidate.path === path)?.name ?? path;

const text = computed(() => {
  switch (problem.kind) {
    case "alreadyRunning":
      return t("start.alreadyRunning");
    case "busy":
      return t("start.busy");
    case "worldInUse":
      return t("start.worldInUse", { name: nameOf(problem.server) });
    case "maybeRunning":
      return t("start.maybeRunning");
    case "noProgram":
      return t("start.noProgram");
    case "noDocker":
      return t("start.noDocker");
    case "noJava":
      return problem.needed
        ? t("start.noJava", { version: problem.needed })
        : t("start.noJavaAtAll");
    case "needsEula":
      return t("start.needsEula");
    case "portInUse":
      return other.value
        ? t("start.portInUse", { port: problem.port, name: other.value.name })
        : t("start.portInUseByProgram", { port: problem.port });
    case "lowMemory":
      return t("start.lowMemory", {
        needed: gigabytes(problem.neededMb),
        free: gigabytes(problem.freeMb),
      });
    case "unprotected":
      return t("start.unprotected", { reason: problem.reason });
    default: {
      const unknown: never = problem;
      return unknown;
    }
  }
});
</script>

<template>
  <AppDialog :title="t('start.title', { name: server.name })" @close="emit('close')">
    <p>{{ text }}</p>
    <p v-if="problem.kind === 'needsEula'" class="break-all text-text select-text">{{ EULA }}</p>
    <p v-if="problem.kind === 'portInUse' && other && problem.control === 'none'">
      {{ t("start.cannotStopOther") }}
    </p>

    <JavaDownload
      v-if="problem.kind === 'noJava'"
      :needed="problem.needed"
      @installed="emit('retry', {})"
    />

    <template #actions>
      <button type="button" class="btn" autofocus @click="emit('close')">
        {{ t("cancel") }}
      </button>
      <button
        v-if="problem.kind === 'needsEula'"
        type="button"
        class="btn btn-brand"
        @click="emit('acceptEula')"
      >
        {{ t("start.acceptEula") }}
      </button>
      <button
        v-if="problem.kind === 'maybeRunning'"
        type="button"
        class="btn"
        @click="emit('retry', { allowHiddenJava: true })"
      >
        {{ t("start.anyway") }}
      </button>
      <button
        v-if="problem.kind === 'lowMemory'"
        type="button"
        class="btn btn-brand"
        @click="emit('retry', { allowLowMemory: true })"
      >
        {{ t("start.anyway") }}
      </button>
      <template v-if="problem.kind === 'portInUse'">
        <button
          v-if="problem.freePort"
          type="button"
          class="btn"
          @click="emit('retry', { port: problem.freePort })"
        >
          {{ t("start.otherPort", { port: problem.freePort }) }}
        </button>
        <button
          v-if="other && problem.control !== 'none'"
          type="button"
          class="btn btn-brand"
          @click="emit('stopOther')"
        >
          {{ t("start.stopOther") }}
        </button>
      </template>
    </template>
  </AppDialog>
</template>
