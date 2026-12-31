import { computed, readonly, shallowRef } from "vue";

/** The page keeps them, because the core does not need them. */
const STORED = "side-panel";
const USUAL = 240;
const MIN = 192;
const MAX = 420;
/** Only the icons. */
const COLLAPSED = 64;
/** Between the two, the border jumps to the nearest one. */
const COLLAPSES_BELOW = (COLLAPSED + MIN) / 2;

/** In a small window, the server keeps more than half of the room. */
const highest = () => Math.min(MAX, Math.floor(innerWidth * 0.45));
const within = (width: number) => Math.round(Math.max(MIN, Math.min(width, highest())));

function stored() {
  const [width, state] = (localStorage.getItem(STORED) ?? "").split(" ");
  return { width: within(Number(width) || USUAL), isCollapsed: state === "collapsed" };
}

/** The width of the side panel, and whether it shows only the icons. */
export function useSidePanel() {
  const start = stored();
  /** The one of the open panel, also while it is collapsed. */
  const open = shallowRef(start.width);
  const isCollapsed = shallowRef(start.isCollapsed);

  return {
    width: computed(() => (isCollapsed.value ? COLLAPSED : open.value)),
    isCollapsed: readonly(isCollapsed),
    min: COLLAPSED,
    narrowestOpen: MIN,
    highest,
    /** It does not save, because it runs for each movement of the pointer. */
    resize(next: number) {
      isCollapsed.value = next < COLLAPSES_BELOW;
      if (!isCollapsed.value) open.value = within(next);
    },
    reset() {
      isCollapsed.value = false;
      open.value = within(USUAL);
    },
    toggle: () => void (isCollapsed.value = !isCollapsed.value),
    save: () =>
      localStorage.setItem(STORED, `${open.value} ${isCollapsed.value ? "collapsed" : "open"}`),
  };
}
