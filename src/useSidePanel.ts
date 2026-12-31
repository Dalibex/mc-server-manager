import { computed, onScopeDispose, readonly, shallowRef } from "vue";

/** The page keeps them, because the core does not need them. */
const STORED = "side-panel";
const USUAL = 240;
const MIN = 192;
const MAX = 420;
/** Only the icons. */
const COLLAPSED = 64;
/** Between the two, the border jumps to the nearest one. */
const COLLAPSES_BELOW = (COLLAPSED + MIN) / 2;

function stored() {
  const [width, state] = (localStorage.getItem(STORED) ?? "").split(" ");
  return { width: Number(width) || USUAL, isCollapsed: state === "collapsed" };
}

/** The width of the side panel, and whether it shows only the icons. */
export function useSidePanel() {
  const room = shallowRef(innerWidth);
  const notice = () => (room.value = innerWidth);
  addEventListener("resize", notice);
  onScopeDispose(() => removeEventListener("resize", notice));

  /** In a small window, the server keeps more than half of the room. */
  const highest = computed(() => Math.min(MAX, Math.floor(room.value * 0.45)));
  const within = (width: number) => Math.round(Math.max(MIN, Math.min(width, highest.value)));

  const start = stored();
  /** The one that the user wants for the open panel, also while it is collapsed. */
  const wanted = shallowRef(start.width);
  const open = computed(() => within(wanted.value));
  const isCollapsed = shallowRef(start.isCollapsed);

  return {
    width: computed(() => (isCollapsed.value ? COLLAPSED : open.value)),
    isCollapsed: readonly(isCollapsed),
    min: COLLAPSED,
    narrowestOpen: MIN,
    highest: readonly(highest),
    /** It does not save, because it runs for each movement of the pointer. */
    resize(next: number) {
      isCollapsed.value = next < COLLAPSES_BELOW;
      if (!isCollapsed.value) wanted.value = within(next);
    },
    reset() {
      isCollapsed.value = false;
      wanted.value = USUAL;
    },
    toggle: () => void (isCollapsed.value = !isCollapsed.value),
    save: () =>
      localStorage.setItem(STORED, `${wanted.value} ${isCollapsed.value ? "collapsed" : "open"}`),
  };
}
