import { onScopeDispose, readonly, shallowReadonly, shallowRef, type Ref } from "vue";

/** A place where something can fall. */
export interface Spot<Target> {
  /** Its height in the window. */
  y: number;
  target: Target;
}

/** The nearest one, so that something always answers to the pointer. */
export function nearest<Target>(spots: readonly Spot<Target>[], y: number): Spot<Target> | null {
  return spots.reduce<Spot<Target> | null>(
    (best, spot) => (!best || Math.abs(spot.y - y) < Math.abs(best.y - y) ? spot : best),
    null,
  );
}

/** Less than this is a click with a hand that shakes. */
const STARTS_AT = 6;
/** Farther than this from the side of the list, nothing falls in it. */
const FAR = 80;
/** Near the top and the bottom, the list moves on its own. */
const EDGE = 48;
const PIXELS_PER_MS = 0.6;

/** Drags the rows of a list with the pointer. Tauri keeps the drag of the browser for files. A finger
 * moves the list, so it does not drag. */
export function useListDrag<Item, Target>({
  area,
  spotsOf,
  drop,
}: {
  /** The list, with its own scroll. */
  area: Readonly<Ref<HTMLElement | null>>;
  spotsOf: (item: Item) => readonly Spot<Target>[];
  drop: (item: Item, target: Target) => void;
}) {
  const item = shallowRef<Item | null>(null);
  const spot = shallowRef<Spot<Target> | null>(null);
  const pointer = shallowRef({ x: 0, y: 0 });
  let end: (() => void) | null = null;

  function grab(event: PointerEvent, grabbed: Item) {
    if (event.button !== 0 || event.pointerType === "touch" || end) return;
    const { pointerId, clientX: startX, clientY: startY } = event;
    let x = startX;
    let y = startY;
    let frame = 0;
    let lastTime = 0;

    function look() {
      const list = area.value?.getBoundingClientRect();
      const isNear = list && x > list.left - FAR && x < list.right + FAR;
      spot.value = isNear ? nearest(spotsOf(grabbed), y) : null;
    }
    function scroll(time: number) {
      const list = area.value;
      if (!list) return;
      const { top, bottom, height } = list.getBoundingClientRect();
      const edge = Math.min(EDGE, height / 3);
      const over = Math.min(0, y - top - edge) + Math.max(0, y - bottom + edge);
      const part = Math.max(-1, Math.min(over / edge, 1));
      // The event of the scroll looks for the new place
      if (part && lastTime) list.scrollTop += part * PIXELS_PER_MS * (time - lastTime);
      lastTime = time;
      frame = requestAnimationFrame(scroll);
    }
    function start() {
      item.value = grabbed;
      area.value?.setPointerCapture(pointerId);
      document.documentElement.classList.add("dragging");
      frame = requestAnimationFrame(scroll);
    }
    function move(next: PointerEvent) {
      if (next.pointerId !== pointerId) return;
      // The button went up where the page could not see it
      if (!(next.buttons & 1)) return end?.();
      ({ clientX: x, clientY: y } = next);
      if (item.value === null) {
        if (Math.hypot(x - startX, y - startY) < STARTS_AT) return;
        start();
      }
      pointer.value = { x, y };
      look();
    }
    function release(last: PointerEvent) {
      if (last.pointerId !== pointerId) return;
      const target = spot.value?.target;
      const wasDragging = item.value !== null;
      end?.();
      if (!wasDragging) return;
      ignoreClick();
      if (target !== undefined) drop(grabbed, target);
    }
    function cancel(last: PointerEvent) {
      if (last.pointerId === pointerId) end?.();
    }
    function press(key: KeyboardEvent) {
      if (key.key !== "Escape" || item.value === null) return;
      key.preventDefault();
      key.stopPropagation();
      end?.();
      // The button of the mouse is still down. If it goes up out of sight, the next one is new.
      const waiting = new AbortController();
      const { signal } = waiting;
      addEventListener("pointerup", () => (waiting.abort(), ignoreClick()), { signal });
      addEventListener("pointerdown", () => waiting.abort(), { signal, capture: true });
    }

    const listening = new AbortController();
    const { signal } = listening;
    addEventListener("pointermove", move, { signal });
    addEventListener("pointerup", release, { signal });
    addEventListener("pointercancel", cancel, { signal });
    addEventListener("keydown", press, { signal, capture: true });
    area.value?.addEventListener("scroll", () => item.value !== null && look(), { signal });
    end = () => {
      end = null;
      listening.abort();
      cancelAnimationFrame(frame);
      if (area.value?.hasPointerCapture(pointerId)) area.value.releasePointerCapture(pointerId);
      document.documentElement.classList.remove("dragging");
      item.value = null;
      spot.value = null;
    };
  }

  onScopeDispose(() => end?.());

  return {
    item: shallowReadonly(item),
    spot: shallowReadonly(spot),
    pointer: readonly(pointer),
    grab,
  };
}

/** The browser takes the end of a drag also as a click. */
function ignoreClick() {
  const ignoring = new AbortController();
  addEventListener(
    "click",
    (event) => {
      event.preventDefault();
      event.stopPropagation();
    },
    { capture: true, signal: ignoring.signal },
  );
  setTimeout(() => ignoring.abort());
}
