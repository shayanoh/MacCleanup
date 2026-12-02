import { expect, test } from "@playwright/test";
import { squarify } from "../src/squarify";

const items = [60, 25, 12, 2, 1, 0].map((v, i) => ({ v, i }));

test("tiles fill the box in proportion and do not overlap", () => {
  const tiles = squarify(items, 0, 0, 800, 300);
  expect(tiles.map((t) => t.i)).toEqual([0, 1, 2, 3, 4]);
  for (const t of tiles) expect(t.w * t.h).toBeCloseTo((t.v / 100) * 240000, 3);
  for (const a of tiles)
    for (const b of tiles) {
      if (a === b) continue;
      const w = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x);
      const h = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y);
      expect(w > 0.001 && h > 0.001).toBe(false);
    }
});

test("nothing, one item and an empty box", () => {
  expect(squarify([], 0, 0, 10, 10)).toEqual([]);
  expect(squarify([{ v: 0 }], 0, 0, 10, 10)).toEqual([]);
  expect(squarify([{ v: 5 }], 1, 2, 10, 20)).toEqual([
    { v: 5, x: 1, y: 2, w: 10, h: 20 },
  ]);
  expect(squarify([{ v: 5 }], 0, 0, -3, 20)).toEqual([]);
});
