<script setup lang="ts">
import { computed, onMounted, shallowRef, useId, useTemplateRef, watch } from "vue";
import { useI18n } from "vue-i18n";
import { cropLimits, isPixelArt, moveCrop, zoomCrop, type Crop, type Size } from "../crop";

/** The user moves and zooms an image behind a fixed frame, which is what the picture shows. */
const { image, picture } = defineProps<{
  image: ImageBitmap;
  /** The picture that the part becomes. */
  picture: Size;
}>();
const crop = defineModel<Crop>({ required: true });
const { t } = useI18n();
const id = useId();

/** The canvas shows some of the image around the frame. In pixels of the page. */
const EDGE = 32;
const isWide = computed(() => picture.width > picture.height);
const frame = computed(() => {
  const width = isWide.value ? 400 : 200;
  return { width, height: Math.round((width * picture.height) / picture.width) };
});
const view = computed(() => ({
  width: frame.value.width + 2 * EDGE,
  height: frame.value.height + 2 * EDGE,
}));

const canvas = useTemplateRef("canvas");
const limits = computed(() => cropLimits(image, picture));
/** Pixels of the page for each one of the image. */
const scale = computed(() => frame.value.width / crop.value.width);

function draw() {
  const target = canvas.value;
  const context = target?.getContext("2d");
  if (!target || !context) return;
  const density = window.devicePixelRatio || 1;
  target.width = view.value.width * density;
  target.height = view.value.height * density;
  context.scale(density, density);
  context.imageSmoothingEnabled = !isPixelArt(crop.value, picture);
  const { x, y } = crop.value;
  const place = [
    EDGE - x * scale.value,
    EDGE - y * scale.value,
    image.width * scale.value,
    image.height * scale.value,
  ] as const;
  context.globalAlpha = 0.3;
  context.drawImage(image, ...place);
  context.globalAlpha = 1;
  context.save();
  context.beginPath();
  context.rect(EDGE, EDGE, frame.value.width, frame.value.height);
  context.clip();
  context.clearRect(EDGE, EDGE, frame.value.width, frame.value.height);
  context.drawImage(image, ...place);
  context.restore();
}
onMounted(draw);
watch([crop, () => image], draw);

/** Where the pointer was. */
let last: { x: number; y: number } | null = null;
const isMoving = shallowRef(false);

function grab(event: PointerEvent) {
  if (event.button !== 0 || !(event.currentTarget instanceof HTMLElement)) return;
  event.currentTarget.setPointerCapture(event.pointerId);
  last = { x: event.clientX, y: event.clientY };
  isMoving.value = true;
}

function move(event: PointerEvent) {
  if (!last) return;
  // The image follows the pointer, so the frame goes the other way
  const right = (last.x - event.clientX) / scale.value;
  const down = (last.y - event.clientY) / scale.value;
  last = { x: event.clientX, y: event.clientY };
  crop.value = moveCrop(image, crop.value, right, down);
}

function release() {
  last = null;
  isMoving.value = false;
}

const zoomTo = (width: number) => (crop.value = zoomCrop(image, picture, crop.value, width));

function wheel({ deltaY }: WheelEvent) {
  // Zero is a movement to the sides
  if (deltaY) zoomTo(crop.value.width * (deltaY > 0 ? 1.1 : 1 / 1.1));
}

function press(event: KeyboardEvent) {
  const step = crop.value.width / 20;
  const way = {
    ArrowLeft: [-step, 0],
    ArrowRight: [step, 0],
    ArrowUp: [0, -step],
    ArrowDown: [0, step],
  }[event.key];
  if (!way) return;
  event.preventDefault();
  crop.value = moveCrop(image, crop.value, way[0], way[1]);
}

/** The bar goes from the whole image to the closest look, and each step looks the same. */
const zoom = computed({
  get: () => Math.log(limits.value.max / crop.value.width),
  set: (value) => zoomTo(limits.value.max / Math.exp(value)),
});
const mostZoom = computed(() => Math.log(limits.value.max / limits.value.min));
</script>

<template>
  <div
    class="grid justify-items-center gap-2"
    :class="{ 'sm:grid-cols-[auto_1fr] sm:items-center sm:gap-4': !isWide }"
  >
    <div
      class="relative touch-none overflow-hidden rounded-xl bg-base"
      :class="isMoving ? 'cursor-grabbing' : 'cursor-grab'"
      :style="{ width: `${view.width}px`, height: `${view.height}px` }"
      role="application"
      tabindex="0"
      :aria-label="t('icon.frame')"
      :aria-describedby="`${id}-help`"
      @pointerdown="grab"
      @pointermove="move"
      @pointerup="release"
      @pointercancel="release"
      @lostpointercapture="release"
      @wheel.prevent="wheel"
      @keydown="press"
    >
      <canvas ref="canvas" class="size-full" aria-hidden="true" />
      <div
        class="pointer-events-none absolute border-2 border-brand"
        :style="{ inset: `${EDGE - 2}px` }"
        aria-hidden="true"
      />
    </div>
    <div class="grid w-full gap-2">
      <p :id="`${id}-help`" class="text-sm">{{ t("icon.frameHelp") }}</p>
      <template v-if="mostZoom > 0">
        <label :for="`${id}-zoom`" class="text-sm">{{ t("icon.zoom") }}</label>
        <input :id="`${id}-zoom`" v-model.number="zoom" type="range" min="0" :max="mostZoom" step="any" />
      </template>
    </div>
  </div>
</template>
