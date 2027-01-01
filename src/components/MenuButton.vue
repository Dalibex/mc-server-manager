<script setup lang="ts">
import { nextTick, shallowRef, useId, useTemplateRef } from "vue";

/** Three dots that open a list of options, with a `MenuItem` for each one. The browser closes it with
 * Escape or a click outside, and gives the focus back to the button. An option closes it before it
 * acts, so that a dialog that it opens also returns the focus to the button. */
defineProps<{ label: string }>();
defineSlots<{ default(): unknown }>();
const id = useId();
const button = useTemplateRef("button");
const menu = useTemplateRef("menu");
const isOpen = shallowRef(false);
const place = shallowRef<Record<string, string>>({});

const WIDTH = 240;
const GAP = 4;
const MARGIN = 8;

/** Under the button, or over it in the lower half of the window. */
function prepare(event: Event) {
  if (!(event instanceof ToggleEvent) || event.newState !== "open" || !button.value) return;
  const { left, top, bottom } = button.value.getBoundingClientRect();
  const isLow = top + bottom > innerHeight;
  const room = isLow ? top : innerHeight - bottom;
  place.value = {
    width: `${WIDTH}px`,
    left: `${Math.max(MARGIN, Math.min(left, innerWidth - WIDTH - MARGIN))}px`,
    maxHeight: `${room - GAP - MARGIN}px`,
    ...(isLow ? { bottom: `${innerHeight - top + GAP}px` } : { top: `${bottom + GAP}px` }),
  };
  isOpen.value = true;
}

const items = () => [
  ...(menu.value?.querySelectorAll<HTMLElement>("[role^=menuitem]:not(:disabled)") ?? []),
];

async function notice(event: Event) {
  if (!(event instanceof ToggleEvent)) return;
  isOpen.value = event.newState === "open";
  await nextTick();
  if (isOpen.value) items()[0]?.focus();
}

function press(event: KeyboardEvent) {
  // The next button is after this one, and not after the menu
  if (event.key === "Tab") return menu.value?.hidePopover();
  const all = items();
  const now = all.findIndex((item) => item === document.activeElement);
  const next = {
    ArrowDown: (now + 1) % all.length,
    ArrowUp: (Math.max(now, 0) - 1 + all.length) % all.length,
    Home: 0,
    End: all.length - 1,
  }[event.key];
  if (next === undefined) return;
  event.preventDefault();
  all[next]?.focus();
}
</script>

<template>
  <div>
    <button
      ref="button"
      type="button"
      class="grid size-8 shrink-0 place-items-center rounded-lg text-muted transition-colors hover:bg-line hover:text-text focus-visible:-outline-offset-2 aria-expanded:bg-line aria-expanded:text-text"
      aria-haspopup="menu"
      :aria-expanded="isOpen"
      :aria-label="label"
      :title="label"
      :popovertarget="id"
    >
      <svg viewBox="0 0 16 16" class="size-4" fill="currentColor" aria-hidden="true">
        <circle cx="3" cy="8" r="1.300" />
        <circle cx="8" cy="8" r="1.300" />
        <circle cx="13" cy="8" r="1.300" />
      </svg>
    </button>
    <div
      :id="id"
      ref="menu"
      popover
      role="menu"
      :aria-label="label"
      class="fixed inset-auto overflow-y-auto overscroll-contain rounded-xl border border-line bg-raised p-1 text-text shadow-xl shadow-black/30"
      :style="place"
      @beforetoggle="prepare"
      @toggle="notice"
      @keydown="press"
      @click.capture="menu?.hidePopover()"
    >
      <slot v-if="isOpen" />
    </div>
  </div>
</template>
