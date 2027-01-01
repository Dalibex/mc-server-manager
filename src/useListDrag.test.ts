import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, shallowRef, type EffectScope } from "vue";
import { nearest, useListDrag, type Spot } from "./useListDrag";

/** As much of an element as the drag uses. */
class List extends EventTarget {
  scrollTop = 0;
  constructor(
    readonly top: number,
    readonly height: number,
  ) {
    super();
  }
  getBoundingClientRect = () => ({
    left: 0,
    right: 200,
    top: this.top,
    bottom: this.top + this.height,
    height: this.height,
  });
  setPointerCapture = vi.fn();
  hasPointerCapture = () => false;
}

const page = new EventTarget();
const classes = new Set<string>();
vi.stubGlobal("addEventListener", page.addEventListener.bind(page));
vi.stubGlobal("document", {
  documentElement: {
    classList: { add: (name: string) => classes.add(name), remove: (name: string) => classes.delete(name) },
  },
});
let frames: ((time: number) => void)[] = [];
vi.stubGlobal("requestAnimationFrame", (run: (time: number) => void) => frames.push(run));
vi.stubGlobal("cancelAnimationFrame", () => (frames = []));

function send(type: string, more: object = {}) {
  const event = new Event(type, { cancelable: true });
  page.dispatchEvent(Object.assign(event, { pointerId: 1, buttons: 1, clientX: 50, ...more }));
  return event;
}

let scope: EffectScope;
beforeEach(() => (scope = effectScope()));
afterEach(() => scope.stop());

const spots: Spot<string>[] = [
  { y: 100, target: "first" },
  { y: 150, target: "second" },
];

function open() {
  const list = new List(100, 300);
  const drop = vi.fn();
  const area = shallowRef(list as unknown as HTMLElement);
  const drag = scope.run(() => useListDrag({ area, spotsOf: () => spots, drop }))!;
  const grab = (more: object = {}) =>
    drag.grab(
      {
        button: 0,
        pointerType: "mouse",
        pointerId: 1,
        clientX: 50,
        clientY: 110,
        ...more,
      } as unknown as PointerEvent,
      "server",
    );
  return { ...drag, drop, grab, list };
}

test("finds the nearest place, and none in an empty list", () => {
  expect(nearest(spots, 0)?.target).toBe("first");
  expect(nearest(spots, 126)?.target).toBe("second");
  expect(nearest([], 10)).toBeNull();
});

test("a click with a small movement does not drag", () => {
  const { grab, item, drop } = open();
  grab();
  send("pointermove", { clientY: 113 });
  expect(item.value).toBeNull();
  send("pointerup", { clientY: 113, buttons: 0 });
  expect(drop).not.toHaveBeenCalled();
  expect(send("click").defaultPrevented).toBe(false);
});

test("drops in the nearest place, and the end of the drag is not a click", async () => {
  const { grab, item, spot, pointer, drop } = open();
  grab();
  send("pointermove", { clientY: 145 });
  expect([item.value, spot.value?.target, pointer.value.y]).toEqual(["server", "second", 145]);
  expect(classes.has("dragging")).toBe(true);
  send("pointerup", { clientY: 145, buttons: 0 });
  expect(drop.mock.calls).toEqual([["server", "second"]]);
  expect([item.value, classes.size, frames.length]).toEqual([null, 0, 0]);
  expect(send("click").defaultPrevented).toBe(true);
  await new Promise((resolve) => setTimeout(resolve, 1));
  expect(send("click").defaultPrevented).toBe(false);
});

test("Escape, a lost button and a place far from the list drop nothing", () => {
  const { grab, item, spot, drop } = open();
  const ends = [
    () => send("keydown", { key: "Escape" }),
    () => send("pointermove", { clientY: 150, buttons: 0 }),
    () => send("pointercancel"),
    () => {
      send("pointermove", { clientX: 500, clientY: 150 });
      expect(spot.value).toBeNull();
      send("pointerup", { buttons: 0 });
    },
  ];
  for (const end of ends) {
    grab();
    send("pointermove", { clientY: 150 });
    expect(item.value).toBe("server");
    end();
    expect(item.value).toBeNull();
    send("pointerup", { buttons: 0 });
  }
  expect(drop).not.toHaveBeenCalled();
});

test("after Escape, the button that goes up does not click, and the next press does", async () => {
  const { grab } = open();
  const cancelDrag = () => {
    grab();
    send("pointermove", { clientY: 150 });
    send("keydown", { key: "Escape" });
  };
  cancelDrag();
  send("pointerup", { buttons: 0 });
  expect(send("click").defaultPrevented).toBe(true);
  await new Promise((resolve) => setTimeout(resolve, 1));
  // The page never saw the button go up
  cancelDrag();
  send("pointerdown");
  send("pointerup", { buttons: 0 });
  expect(send("click").defaultPrevented).toBe(false);
});

test("only the main button of a mouse or a pen drags, and only one at once", () => {
  const { grab, item } = open();
  for (const more of [{ button: 2 }, { pointerType: "touch" }]) {
    grab(more);
    send("pointermove", { clientY: 150 });
    expect(item.value).toBeNull();
  }
  grab();
  send("pointermove", { clientY: 150, pointerId: 2 });
  expect(item.value).toBeNull();
});

test("the list moves while the pointer is near its end", () => {
  const { grab, list } = open();
  const tick = (time: number) => frames.splice(0).forEach((run) => run(time));
  grab();
  send("pointermove", { clientY: 250 });
  tick(1000);
  tick(1100);
  expect(list.scrollTop).toBe(0);
  send("pointermove", { clientY: 400 });
  tick(1200);
  expect(list.scrollTop).toBe(60);
});
