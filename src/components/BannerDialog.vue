<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, shallowRef, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import { gameView, type Server } from "../api";
import { BANNER, cropOf, type Crop } from "../crop";
import { useErrorText } from "../errors";
import { loadViews, viewImage } from "../gameViews";
import { pictureFromCrop } from "../picture";
import { bannerOf, changeBanner, hasOwnBanner, usualBannerOf } from "../serverBanners";
import AppDialog from "./AppDialog.vue";
import ImageFrame from "./ImageFrame.vue";

/** The user chooses an image or a landscape of the game, and the part of it that they want. Nothing
 * changes until they save. */
const { server } = defineProps<{ server: Server }>();
const emit = defineEmits<{ close: [] }>();
const { t } = useI18n();
const errorText = useErrorText();
const id = useId();

type Choice =
  | { kind: "same" }
  | { kind: "none" }
  | { kind: "new"; image: ImageBitmap; crop: Crop; name: string; view: string | null };
const choice = shallowRef<Choice>({ kind: "same" });
function setChoice(next: Choice) {
  const before = choice.value;
  const isOther = before.kind === "new" && !(next.kind === "new" && next.image === before.image);
  // A large image takes a lot of memory
  if (isOther) before.image.close();
  choice.value = next;
}

const shown = computed(() =>
  choice.value.kind === "none" ? usualBannerOf(server) : bannerOf(server),
);
/** The preview is a drawing, so this says the same for people who cannot see it. */
const said = computed(() => {
  if (choice.value.kind === "new") return t("icon.chosen", { name: choice.value.name });
  return choice.value.kind === "none" ? t("banner.none") : "";
});
const canRemove = computed(() =>
  choice.value.kind === "same" ? hasOwnBanner(server) : choice.value.kind === "new",
);

const error = shallowRef<string | null>(null);
const isSaving = shallowRef(false);
/** A large photo takes a moment. */
const isOpening = shallowRef(false);
const fileInput = useTemplateRef("fileInput");

/** The last choice wins, also if an earlier image takes longer to open. */
let turn = 0;
onBeforeUnmount(() => {
  turn++;
  setChoice({ kind: "same" });
});

async function open(name: string, read: () => Promise<Blob>, view: string | null) {
  if (isSaving.value) return;
  const mine = ++turn;
  error.value = null;
  isOpening.value = true;
  try {
    const image = await createImageBitmap(await read());
    if (mine === turn) {
      setChoice({ kind: "new", image, crop: cropOf(image, BANNER), name, view });
    } else image.close();
  } catch {
    if (mine === turn) error.value = t("icon.wrongImage");
  }
  if (mine === turn) isOpening.value = false;
}

function chooseFile(event: Event) {
  if (!(event.target instanceof HTMLInputElement)) return;
  const file = event.target.files?.[0];
  // The same file again must also count as a change
  event.target.value = "";
  if (file) void open(file.name, async () => file, null);
}

function reframe(crop: Crop) {
  if (choice.value.kind === "new" && !isSaving.value) setChoice({ ...choice.value, crop });
}

function remove() {
  if (isSaving.value) return;
  turn++;
  isOpening.value = false;
  error.value = null;
  setChoice({ kind: hasOwnBanner(server) ? "none" : "same" });
  // The button disappears
  fileInput.value?.focus();
}

async function save() {
  if (choice.value.kind === "same") return emit("close");
  isSaving.value = true;
  error.value = null;
  try {
    const { value } = choice;
    await changeBanner(
      server,
      value.kind === "new" ? await pictureFromCrop(value.image, BANNER, value.crop) : null,
    );
    emit("close");
  } catch (reason) {
    error.value = errorText(reason);
  }
  isSaving.value = false;
}

const openView = (name: string, title: string) =>
  open(title, async () => new Blob([await gameView(name)]), name);

const views = shallowRef<{ name: string; image: string }[]>([]);
onMounted(async () => {
  // One after another, so that the first ones appear at once
  for (const name of await loadViews()) {
    const image = await viewImage(name);
    if (image) views.value = [...views.value, { name, image }];
  }
});
</script>

<template>
  <AppDialog :title="t('banner.title', { name: server.name })" @close="emit('close')">
    <p>{{ t("banner.text") }}</p>
    <ImageFrame
      v-if="choice.kind === 'new'"
      :image="choice.image"
      :picture="BANNER"
      :model-value="choice.crop"
      @update:model-value="reframe"
    />
    <img
      v-else-if="shown"
      :src="shown"
      alt=""
      draggable="false"
      class="aspect-[16/5] w-full rounded-xl object-cover"
    />

    <div class="flex flex-wrap items-center gap-2">
      <label
        :for="`${id}-file`"
        class="btn cursor-pointer text-text focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-brand"
      >
        {{ t("icon.choose") }}
        <input
          :id="`${id}-file`"
          ref="fileInput"
          type="file"
          class="sr-only"
          accept="image/png,image/jpeg,image/webp,image/gif,image/bmp"
          @change="chooseFile"
        />
      </label>
      <button v-if="canRemove" type="button" class="btn text-text" @click="remove">
        {{ t("banner.remove") }}
      </button>
      <p class="text-sm">{{ t("banner.bestSize", { ...BANNER }) }}</p>
    </div>

    <div v-if="views.length" class="grid gap-2" role="group" :aria-labelledby="`${id}-views`">
      <p :id="`${id}-views`">{{ t("banner.game") }}</p>
      <div
        class="grid max-h-56 auto-rows-max grid-cols-[repeat(auto-fill,minmax(9rem,1fr))] gap-2 overflow-y-auto p-0.5"
      >
        <button
          v-for="({ name, image }, index) in views"
          :key="name"
          type="button"
          class="overflow-hidden rounded-lg border-2 border-transparent transition-colors hover:border-control aria-pressed:border-brand"
          :aria-pressed="choice.kind === 'new' && choice.view === name"
          :aria-label="t('banner.view', { n: index + 1 })"
          @click="openView(name, t('banner.view', { n: index + 1 }))"
        >
          <img :src="image" alt="" draggable="false" class="aspect-[16/5] w-full object-cover" />
        </button>
      </div>
    </div>

    <p role="status" class="sr-only">{{ said }}</p>
    <p v-if="error" role="alert" class="break-words text-warn">{{ error }}</p>
    <template #actions>
      <button type="button" class="btn" @click="emit('close')">{{ t("cancel") }}</button>
      <button
        type="button"
        class="btn btn-brand"
        :disabled="choice.kind === 'same' || isSaving || isOpening"
        @click="save"
      >
        {{ t("icon.save") }}
      </button>
    </template>
  </AppDialog>
</template>
