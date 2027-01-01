<script setup lang="ts">
import { computed, onMounted, shallowRef, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import AppDialog from "./AppDialog.vue";

/** Asks for the name of a group, a new one or one that has another name. */
const { name = "" } = defineProps<{ title: string; action: string; name?: string }>();
const emit = defineEmits<{ save: [name: string]; close: [] }>();
const { t } = useI18n();
const id = useId();
const LONGEST = 40;

const text = shallowRef(name);
const clean = computed(() => text.value.trim());
const field = useTemplateRef("field");
// The dialog has just put the focus there
onMounted(() => field.value?.select());

function save() {
  if (!clean.value) return;
  emit("save", clean.value);
  emit("close");
}
</script>

<template>
  <AppDialog :title="title" @close="emit('close')">
    <form :id="`${id}-form`" class="grid gap-1" @submit.prevent="save">
      <label :for="`${id}-name`">{{ t("groups.name") }}</label>
      <input
        :id="`${id}-name`"
        ref="field"
        v-model="text"
        type="text"
        class="field text-text"
        autocomplete="off"
        autofocus
        :maxlength="LONGEST"
      />
    </form>
    <template #actions>
      <button type="button" class="btn" @click="emit('close')">{{ t("cancel") }}</button>
      <button type="submit" class="btn btn-brand" :form="`${id}-form`" :disabled="!clean">
        {{ action }}
      </button>
    </template>
  </AppDialog>
</template>
