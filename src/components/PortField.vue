<script setup lang="ts">
import { computed, useId } from "vue";
import { useI18n } from "vue-i18n";
import { portUser } from "../api";
import { PORTS } from "../newServerForm";
import { useAnswer } from "../useAnswer";
import { parseWhole } from "../wholeNumber";

/** The port of a new server. Two servers can have the same one, but not at the same time. */
const model = defineModel<string>({ required: true });
const { t } = useI18n();
const id = useId();

const port = computed(() => parseWhole(model.value, PORTS.min, PORTS.max));
const user = useAnswer(
  () => port.value,
  async (asked) => (asked === null ? null : portUser(asked).catch(() => null)),
);
const help = computed(() => {
  switch (user.value?.kind) {
    case "nobody":
      return t("newServer.portFree");
    case "server":
      return t("newServer.portServer", { name: user.value.name });
    case "program":
      return t("newServer.portProgram");
    case "system":
      return t("newServer.portSystem");
    default:
      return "";
  }
});
</script>

<template>
  <div class="flex flex-wrap items-center gap-x-6 gap-y-2">
    <label :for="id">{{ t("newServer.port") }}</label>
    <input
      :id="id"
      v-model="model"
      type="text"
      inputmode="numeric"
      class="field ml-auto w-28 text-right tabular-nums"
      autocomplete="off"
      :aria-invalid="port === null"
      :aria-describedby="`${id}-help`"
    />
    <div :id="`${id}-help`" class="min-h-5 w-full text-sm">
      <p v-if="port === null" role="alert" class="text-warn">{{ t("numberBetween", PORTS) }}</p>
      <p
        v-else
        role="status"
        class="wrap-anywhere"
        :class="user?.kind === 'nobody' ? 'text-muted' : 'text-warn'"
      >
        {{ help }}
      </p>
    </div>
  </div>
</template>
