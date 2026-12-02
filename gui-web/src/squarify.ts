export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Squarified treemap: areas in proportion to `v`, filling the box. */
export function squarify<T extends { v: number }>(
  items: T[],
  x: number,
  y: number,
  w: number,
  h: number,
): (T & Box)[] {
  const list = items.filter((i) => i.v > 0);
  const total = list.reduce((s, i) => s + i.v, 0);
  if (!list.length || w <= 0 || h <= 0) return [];
  let rest = list.map((item) => ({ item, a: (item.v / total) * w * h }));
  const out: (T & Box)[] = [];
  const worst = (areas: number[], side: number) => {
    const sum = areas.reduce((p, c) => p + c, 0);
    return Math.max(
      (side * side * Math.max(...areas)) / (sum * sum),
      (sum * sum) / (side * side * Math.min(...areas)),
    );
  };
  while (rest.length) {
    const side = Math.min(w, h);
    let n = 1;
    let current = worst([rest[0].a], side);
    while (n < rest.length) {
      const next = worst(
        rest.slice(0, n + 1).map((r) => r.a),
        side,
      );
      if (next > current) break;
      current = next;
      n++;
    }
    const line = rest.slice(0, n);
    const sum = line.reduce((p, c) => p + c.a, 0);
    if (w >= h) {
      const width = sum / h;
      let cy = y;
      for (const r of line) {
        out.push({ ...r.item, x, y: cy, w: width, h: r.a / width });
        cy += r.a / width;
      }
      x += width;
      w -= width;
    } else {
      const height = sum / w;
      let cx = x;
      for (const r of line) {
        out.push({ ...r.item, x: cx, y, w: r.a / height, h: height });
        cx += r.a / height;
      }
      y += height;
      h -= height;
    }
    rest = rest.slice(n);
  }
  return out;
}
