// The motion between two folders. The old picture is a copy of the DOM as it
// was, laid over the live one until the motion is under way.

import { tick } from "svelte";

export interface Move {
  into: boolean;
  /** The child folder entered or left: the box that opens or closes. */
  child: string;
}

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** A box of the treemap as drawn, with the boxes inside it (map coordinates). */
export interface Tile {
  name: string;
  rect: Rect;
  el: HTMLElement;
  kids: { name: string; rect: Rect; el: HTMLElement }[];
}

export const DURATION = 600;
const TIMING: KeyframeAnimationOptions = {
  duration: DURATION,
  easing: "cubic-bezier(0.45, 0, 0.25, 1)",
  fill: "both",
};

/** `null` when the new folder is neither below nor above the old one. */
export function move(from: string, to: string): Move | null {
  const below = (a: string, b: string) => {
    const base = a.endsWith("/") ? a : `${a}/`;
    return b.length > base.length && b.startsWith(base)
      ? b.slice(base.length).split("/")[0]
      : null;
  };
  const down = below(from, to);
  if (down !== null) return { into: true, child: down };
  const up = below(to, from);
  if (up !== null) return { into: false, child: up };
  return null;
}

function lifeless(el: HTMLElement): HTMLElement {
  for (const e of [el, ...el.querySelectorAll<HTMLElement>("*")]) {
    // Nothing may find or focus a copy.
    e.removeAttribute("data-name");
    e.removeAttribute("data-kid");
    e.removeAttribute("role");
    e.removeAttribute("aria-label");
  }
  return el;
}

/** A lifeless copy of what is on screen now. */
export function ghost(live: HTMLElement): HTMLElement {
  const copy = lifeless(live.cloneNode(true) as HTMLElement);
  copy.classList.add("ghost");
  copy.setAttribute("aria-hidden", "true");
  copy.inert = true;
  return copy;
}

/** Where an element is headed: its own style, not a place half way there. */
function placed(el: HTMLElement): Rect {
  const px = (v: string) => parseFloat(v) || 0;
  const s = el.style;
  return { x: px(s.left), y: px(s.top), w: px(s.width), h: px(s.height) };
}

export function readMap(map: HTMLElement): Tile[] {
  const copy = (el: HTMLElement) => {
    const c = lifeless(el.cloneNode(true) as HTMLElement);
    c.classList.remove("sel", "hov");
    return c;
  };
  return [...map.querySelectorAll<HTMLElement>(":scope > .tile")].map((el) => {
    const rect = placed(el);
    return {
      name: el.dataset.name ?? "",
      rect,
      el: copy(el),
      kids: [...el.querySelectorAll<HTMLElement>(":scope > .kid")].map((k) => {
        const r = placed(k);
        return {
          name: k.dataset.kid ?? "",
          rect: { ...r, x: rect.x + r.x, y: rect.y + r.y },
          el: copy(k),
        };
      }),
    };
  });
}

/** Lays the old picture over the live one; it keeps its room until it goes. */
export function cover(stage: HTMLElement, old: HTMLElement) {
  stage.querySelectorAll(":scope > .ghost").forEach((g) => g.remove());
  stage.style.minHeight = "";
  stage.append(old);
  stage.style.minHeight = `${old.offsetHeight}px`;
}

/** Settles when the motion is over, or was cut short by another. */
function finish(
  stage: HTMLElement,
  top: HTMLElement,
  motions: Animation[],
): Promise<void> {
  const done = () => {
    top.remove();
    if (!stage.querySelector(":scope > .ghost")) stage.style.minHeight = "";
  };
  return Promise.all(motions.map((m) => m.finished)).then(done, done);
}

/** The new list comes from the right going in, from the left going up. */
export function slide(
  stage: HTMLElement,
  old: HTMLElement,
  live: HTMLElement,
  into: boolean,
): Promise<void> {
  const side = into ? 1 : -1;
  return finish(stage, old, [
    old.animate(
      [
        { transform: "none", opacity: 1 },
        { transform: `translateX(${-100 * side}%)`, opacity: 0 },
      ],
      TIMING,
    ),
    live.animate(
      [
        { transform: `translateX(${100 * side}%)`, opacity: 0 },
        { transform: "none", opacity: 1 },
      ],
      { ...TIMING, fill: "none" },
    ),
  ]);
}

const at = (r: Rect) => ({
  left: `${r.x}px`,
  top: `${r.y}px`,
  width: `${r.w}px`,
  height: `${r.h}px`,
});

/** The same box, smaller, about its middle. */
const small = (r: Rect): Rect => ({
  x: r.x + r.w * 0.2,
  y: r.y + r.h * 0.2,
  w: r.w * 0.6,
  h: r.h * 0.6,
});

/** Where `r`, a box of the whole map, lands when the map is squeezed into `box`. */
const within = (r: Rect, map: Rect, box: Rect): Rect => ({
  x: box.x + (r.x / map.w) * box.w,
  y: box.y + (r.y / map.h) * box.h,
  w: (r.w / map.w) * box.w,
  h: (r.h / map.h) * box.h,
});

/**
 * The boxes shared by the two folders move, resize and change colour; the
 * others fade and zoom in or out. Going in, the entered box opens up to the
 * whole map; going up, the map closes into the box of the folder left.
 */
export function morph(
  stage: HTMLElement,
  old: HTMLElement,
  before: Tile[],
  live: HTMLElement,
  { into, child }: Move,
): Promise<void> {
  const after = readMap(live);
  const map = { x: 0, y: 0, w: live.clientWidth, h: live.clientHeight };
  if (!map.w || !map.h) return finish(stage, old, []);
  // The box standing for the folder entered (before) or left (after).
  const folder = (into ? before : after).find((t) => t.name === child);
  const inner = new Map(folder?.kids.map((k) => [k.name, k]));
  const pairs = (into ? after : before).flatMap((tile) => {
    const kid = inner.get(tile.name);
    if (!kid) return [];
    return [into ? { from: kid, to: tile } : { from: tile, to: kid }];
  });
  const paired = new Set(pairs.flatMap((p) => [p.from.el, p.to.el]));
  const leaving = before.filter(
    (t) => !paired.has(t.el) && !(into && t === folder),
  );
  const arriving = after.filter(
    (t) => !paired.has(t.el) && !(!into && t === folder),
  );
  // Nothing inside the box to follow: the whole map grows out of it instead.
  const squeeze = pairs.length === 0 ? folder?.rect : undefined;

  const scene = old.cloneNode(false) as HTMLElement;
  scene.inert = true;
  const motions: Animation[] = [];
  const add = (el: HTMLElement, role: string, frames: Keyframe[]) => {
    el.dataset.move = role;
    scene.append(el);
    motions.push(el.animate(frames, TIMING));
  };
  const lateKids = (el: HTMLElement) =>
    el
      .querySelectorAll(":scope > .kid")
      .forEach((k) =>
        motions.push(
          k.animate(
            [{ opacity: 0 }, { opacity: 0, offset: 0.6 }, { opacity: 1 }],
            TIMING,
          ),
        ),
      );

  for (const t of leaving) {
    const end = !into && squeeze ? within(t.rect, map, squeeze) : small(t.rect);
    add(t.el, "leave", [
      { ...at(t.rect), opacity: 1 },
      { opacity: 0, offset: 0.7 },
      { ...at(end), opacity: 0 },
    ]);
  }
  if (folder) {
    folder.el.querySelectorAll(":scope > .kid").forEach((k) => k.remove());
    add(folder.el, "folder", [
      { ...at(into ? folder.rect : map), opacity: into ? 1 : 0 },
      { ...at(into ? map : folder.rect), opacity: into ? 0 : 1 },
    ]);
  }
  for (const t of arriving) {
    const start =
      into && squeeze ? within(t.rect, map, squeeze) : small(t.rect);
    lateKids(t.el);
    add(t.el, "arrive", [
      { ...at(start), opacity: 0 },
      { opacity: 0, offset: 0.25 },
      { ...at(t.rect), opacity: 1 },
    ]);
  }
  // The two looks differ in padding and type, so their names never show
  // together: the old one is gone before the new one comes.
  const label = (el: HTMLElement, frames: Keyframe[]) =>
    el
      .querySelectorAll(":scope > :not(.kid)")
      .forEach((part) => motions.push(part.animate(frames, TIMING)));
  // Both looks of a shared box travel together, the old one fading off the new.
  for (const { from, to } of pairs) {
    if (into) lateKids(to.el);
    label(from.el, [
      { opacity: 1 },
      { opacity: 0, offset: 0.4 },
      { opacity: 0 },
    ]);
    label(to.el, [{ opacity: 0 }, { opacity: 0, offset: 0.4 }, { opacity: 1 }]);
    add(to.el, "become", [at(from.rect), at(to.rect)]);
    add(from.el, "was", [
      { ...at(from.rect), opacity: 1 },
      { ...at(to.rect), opacity: 0 },
    ]);
  }

  stage.append(scene);
  old.remove();
  return finish(stage, scene, motions);
}

const frame = () => new Promise((done) => requestAnimationFrame(done));

/** Plays changes of folder over a page's graph and list stages. Call the
 * result before the page redraws; `moving` says whether one is playing. */
export function player(moving: (on: boolean) => void) {
  let moves = 0;
  return async (
    mapStage: HTMLElement | undefined,
    listStage: HTMLElement | undefined,
    step: Move,
  ) => {
    const turn = ++moves;
    moving(true);
    const parts = [mapStage, listStage].map((stage) => {
      const live = stage?.firstElementChild as HTMLElement | null;
      if (!stage || !live) return null;
      return { stage, live, old: ghost(live), tiles: readMap(live) };
    });
    // A sidebar that closes on the way must not still be sliding while the
    // new boxes are measured.
    const app = mapStage?.closest(".app");
    app?.classList.add("still");
    await tick();
    for (const part of parts) if (part) cover(part.stage, part.old);
    const [map, list] = parts;
    const bars = map?.live.classList.contains("bars");
    // Sliding starts at once: a longer new list would show below the old one.
    const done: Promise<void>[] = [];
    if (list) done.push(slide(list.stage, list.old, list.live, step.into));
    if (map && bars) done.push(slide(map.stage, map.old, map.live, step.into));
    // The map hears of a new width a frame late.
    await frame();
    await frame();
    if (turn !== moves) return;
    app?.classList.remove("still");
    if (map && !bars && map.live.isConnected)
      done.push(morph(map.stage, map.old, map.tiles, map.live, step));
    await Promise.all(done);
    if (turn === moves) moving(false);
  };
}
