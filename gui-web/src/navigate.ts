// The motion between two folders. The old picture is a copy of the DOM as it
// was, laid over the live one and thrown away when the motion ends.

export interface Move {
  into: boolean;
  /** The child folder entered or left: the tile that is zoomed. */
  child: string;
}

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

const TIMING = { duration: 320, easing: "cubic-bezier(0.3, 0.7, 0.2, 1)" };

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

export function tileRect(map: HTMLElement, name: string): Rect | null {
  const tile = [...map.querySelectorAll<HTMLElement>(".tile")].find(
    (t) => t.dataset.name === name,
  );
  if (!tile) return null;
  return {
    x: tile.offsetLeft,
    y: tile.offsetTop,
    w: tile.offsetWidth,
    h: tile.offsetHeight,
  };
}

/** A lifeless copy of what is on screen now. */
export function ghost(live: HTMLElement): HTMLElement {
  const copy = live.cloneNode(true) as HTMLElement;
  for (const el of [copy, ...copy.querySelectorAll<HTMLElement>("*")]) {
    // Nothing may find or focus the copy.
    el.removeAttribute("data-name");
    el.removeAttribute("role");
    el.removeAttribute("aria-label");
  }
  copy.classList.add("ghost");
  copy.setAttribute("aria-hidden", "true");
  copy.inert = true;
  return copy;
}

function play(
  stage: HTMLElement,
  old: HTMLElement,
  live: HTMLElement,
  leaving: Keyframe[],
  coming: Keyframe[],
) {
  stage.querySelectorAll(":scope > .ghost").forEach((g) => g.remove());
  // The old picture keeps its room until it is gone.
  stage.append(old);
  stage.style.minHeight = `${old.offsetHeight}px`;
  const motions = [
    old.animate(leaving, { ...TIMING, fill: "forwards" }),
    live.animate(coming, TIMING),
  ];
  const done = () => {
    old.remove();
    if (!stage.querySelector(":scope > .ghost")) stage.style.minHeight = "";
  };
  Promise.all(motions.map((m) => m.finished)).then(done, done);
}

/** The new list comes from the right going in, from the left going up. */
export function slide(
  stage: HTMLElement,
  old: HTMLElement,
  live: HTMLElement,
  into: boolean,
) {
  const side = into ? 1 : -1;
  play(
    stage,
    old,
    live,
    [
      { transform: "none", opacity: 1 },
      { transform: `translateX(${-100 * side}%)`, opacity: 0 },
    ],
    [
      { transform: `translateX(${100 * side}%)`, opacity: 0 },
      { transform: "none", opacity: 1 },
    ],
  );
}

/** Going in, a box grows to fill the map; going up, the map shrinks back. */
export function zoom(
  stage: HTMLElement,
  old: HTMLElement,
  live: HTMLElement,
  into: boolean,
  box: Rect | null,
) {
  const width = live.offsetWidth;
  const height = live.offsetHeight;
  if (!width || !height) return;
  const r =
    box && box.w > 0 && box.h > 0
      ? box
      : { x: width / 4, y: height / 4, w: width / 2, h: height / 2 };
  const inBox = `translate(${r.x}px, ${r.y}px) scale(${r.w / width}, ${r.h / height})`;
  const blownUp = `scale(${width / r.w}, ${height / r.h}) translate(${-r.x}px, ${-r.y}px)`;
  const origin = { transformOrigin: "0 0" };
  play(
    stage,
    old,
    live,
    [
      { ...origin, transform: "none", opacity: 1 },
      { ...origin, transform: into ? blownUp : inBox, opacity: 0 },
    ],
    [
      { ...origin, transform: into ? inBox : blownUp, opacity: 0.2 },
      { ...origin, transform: "none", opacity: 1 },
    ],
  );
}
