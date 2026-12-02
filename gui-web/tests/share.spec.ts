import { expect, test } from "@playwright/test";
import { share } from "../src/share";

const line = (id: string, disk: number) => ({ id, disk, hits: [1] });

test("what did not change stays the same object, wherever it moved", () => {
  const old = { seq: 1, lines: [line("a", 1), line("b", 2)], tray: { n: 0 } };
  const next = share(old, {
    seq: 2,
    lines: [line("b", 2), line("a", 5), line("c", 3)],
    tray: { n: 0 },
  });
  expect(next.seq).toBe(2);
  expect(next.tray).toBe(old.tray);
  expect(next.lines[0]).toBe(old.lines[1]);
  expect(next.lines[1]).not.toBe(old.lines[0]);
  expect(next.lines[1]).toEqual(line("a", 5));
  expect(next.lines[1].hits).toBe(old.lines[0].hits);
  expect(next.lines[2]).toEqual(line("c", 3));
});

test("a shorter list, a gone field or another kind is a change", () => {
  const old = { a: [1, 2], b: { x: 1, y: 2 } as object, c: null as unknown };
  const next = share(old, { a: [1], b: { x: 1 }, c: { z: 1 } });
  expect(next).toEqual({ a: [1], b: { x: 1 }, c: { z: 1 } });
  expect(next.b).not.toBe(old.b);
  expect(share(old, structuredClone(old))).toBe(old);
  expect(share(null, old)).toBe(old);
});
