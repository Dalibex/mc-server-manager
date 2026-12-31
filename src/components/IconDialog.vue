<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, shallowRef, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import { gameOptions, type GameOptions, type Server } from "../api";
import { cropOf, ICON, needsFrame, type Crop } from "../crop";
import { useErrorText } from "../errors";
import { imageOf } from "../faces";
import { LOADER_ICONS } from "../loaderIcons";
import { iconFromUrl, pictureFromCrop } from "../picture";
import { changeIcon, iconOf, iconsOf } from "../serverIcons";
import AppDialog from "./AppDialog.vue";
import GameItemPicker from "./GameItemPicker.vue";
import ImageFrame from "./ImageFrame.vue";
import MotdPreview from "./MotdPreview.vue";

/** One picture for the app and for the list of the game. Nothing changes until the user saves. */
const { server, isOn } = defineProps<{ server: Server; isOn: boolean }>();
const emit = defineEmits<{ close: [] }>();
const { t } = useI18n();
const errorText = useErrorText();
const id = useId();

type Loader = Server["loader"];
const LOADERS: readonly Loader[] = [
  "vanilla",
  "fabric",
  "forge",
  "neoforge",
  "paper",
  "unknown",
];

/** One of the pictures that the window offers. */
type Pick = `loader:${Loader}` | `item:${string}`;

type Choice =
  | { kind: "same" }
  | { kind: "none" }
  | { kind: "new"; png: Uint8Array; image: string | null; name: string; pick: Pick | null };
const choice = shallowRef<Choice>({ kind: "same" });
const shown = computed(() => {
  if (choice.value.kind === "new") return choice.value.image;
  return choice.value.kind === "same" ? iconOf(server) : iconsOf(server).world;
});
/** The preview is a drawing, so this says the same for people who cannot see it. */
const said = computed(() => {
  if (choice.value.kind === "new") return t("icon.chosen", { name: choice.value.name });
  return choice.value.kind === "none" ? t("icon.none") : "";
});
const pick = computed(() => (choice.value.kind === "new" ? choice.value.pick : null));
const chosenItem = computed(() =>
  pick.value?.startsWith("item:") ? pick.value.slice("item:".length) : null,
);
const canRemove = computed(() =>
  choice.value.kind === "same" ? iconsOf(server).own !== null : choice.value.kind === "new",
);

const error = shallowRef<string | null>(null);
const isSaving = shallowRef(false);
/** A large photo takes a moment. */
const isOpening = shallowRef(false);
const fileInput = useTemplateRef("fileInput");

/** The last choice wins, also if an earlier image takes longer to open. */
let turn = 0;

/** An image of the user, while they choose the part that they want. */
const frame = shallowRef<{ image: ImageBitmap; name: string; crop: Crop } | null>(null);
function setFrame(next: typeof frame.value) {
  // A large image takes a lot of memory
  if (frame.value && frame.value.image !== next?.image) frame.value.image.close();
  frame.value = next;
}
onBeforeUnmount(() => {
  turn++;
  setFrame(null);
});

async function choose(name: string, make: () => Promise<Uint8Array>, pick: Pick | null) {
  if (isSaving.value) return;
  const mine = ++turn;
  error.value = null;
  isOpening.value = true;
  setFrame(null);
  try {
    const png = await make();
    if (mine !== turn) return;
    choice.value = { kind: "new", png, image: imageOf(png.slice().buffer), name, pick };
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
  if (!file) return;
  void choose(
    file.name,
    async () => {
      const mine = turn;
      const image = await createImageBitmap(file);
      const crop = cropOf(image, ICON);
      const png = await pictureFromCrop(image, ICON, crop);
      if (mine === turn && needsFrame(image, ICON)) setFrame({ image, name: file.name, crop });
      else image.close();
      return png;
    },
    null,
  );
}

/** The preview follows the frame. A slow drawing does not replace a newer one. */
async function reframe(crop: Crop) {
  if (!frame.value || isSaving.value) return;
  const { image, name } = frame.value;
  const mine = ++turn;
  setFrame({ image, name, crop });
  const png = await pictureFromCrop(image, ICON, crop);
  if (mine !== turn) return;
  choice.value = { kind: "new", png, image: imageOf(png.slice().buffer), name, pick: null };
}

function remove() {
  if (isSaving.value) return;
  turn++;
  isOpening.value = false;
  error.value = null;
  setFrame(null);
  choice.value = { kind: iconsOf(server).own ? "none" : "same" };
  // The button disappears
  fileInput.value?.focus();
}

const nameOf = (loader: Loader) => t(loader === "unknown" ? "icon.gray" : `loader.${loader}`);

async function save() {
  if (choice.value.kind === "same") return emit("close");
  isSaving.value = true;
  error.value = null;
  try {
    await changeIcon(server, choice.value.kind === "new" ? choice.value.png : null);
    emit("close");
  } catch (reason) {
    error.value = errorText(reason);
  }
  isSaving.value = false;
}

const options = shallowRef<GameOptions>({});
onMounted(async () => {
  // The preview works without them
  options.value = await gameOptions(server).catch(() => ({}));
});
</script>

<template>
  <AppDialog :title="t('icon.title', { name: server.name })" @close="emit('close')">
    <p>{{ t("icon.text") }}</p>
    <MotdPreview
      :text="options.motd ?? 'A Minecraft Server'"
      :name="server.name"
      :players="`0/${options['max-players'] ?? 20}`"
      :icon="shown"
    />

    <ImageFrame
      v-if="frame"
      :image="frame.image"
      :picture="ICON"
      :model-value="frame.crop"
      @update:model-value="reframe"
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
        {{ t("icon.remove") }}
      </button>
      <p class="text-sm">{{ t("icon.bestSize", { size: ICON.width }) }}</p>
    </div>

    <div class="grid gap-2" role="group" :aria-labelledby="`${id}-ours`">
      <p :id="`${id}-ours`">{{ t("icon.ours") }}</p>
      <div class="flex flex-wrap gap-2">
        <button
          v-for="loader in LOADERS"
          :key="loader"
          type="button"
          class="grid size-14 place-items-center rounded-xl border border-line bg-raised transition-colors hover:border-control aria-pressed:border-2 aria-pressed:border-brand"
          :aria-pressed="pick === `loader:${loader}`"
          :aria-label="nameOf(loader)"
          :title="nameOf(loader)"
          @click="
            choose(nameOf(loader), () => iconFromUrl(LOADER_ICONS[loader]), `loader:${loader}`)
          "
        >
          <img :src="LOADER_ICONS[loader]" alt="" draggable="false" class="size-9 object-contain" />
        </button>
      </div>
    </div>

    <GameItemPicker
      :chosen="chosenItem"
      @choose="(item, make) => choose(item.name, make, `item:${item.id}`)"
    />

    <p v-if="isOn" class="text-sm">{{ t("icon.restart") }}</p>
    <p v-if="server.runtime === 'docker'" class="text-sm">{{ t("icon.docker") }}</p>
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
