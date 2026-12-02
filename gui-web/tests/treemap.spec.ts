import type { Page } from "@playwright/test";
import { expect, push, snap, test } from "./app";

/** A few big folders and a long tail of small ones, as a home folder has. */
const crowded = () => {
  const next = snap();
  const sizes = [
    108, 46, 22, 21, 20, 6, 5, 4, 3.5, 3, 2.5, 2, 1.6, 1.3, 1, 0.8, 0.7, 0.6,
    0.5, 0.45, 0.4, 0.35, 0.3, 0.28, 0.26, 0.24, 0.22, 0.2,
  ];
  const [first] = next.explorer.rows;
  next.explorer.rows = sizes.map((gb, i) => ({
    ...first,
    id: `2:${i}`,
    key: `k${i}`,
    name: `folder ${i}`,
    disk: gb * 1e9,
    kids:
      i === 0
        ? sizes.slice(0, 12).map((v) => ({
            name: `kid ${v}`,
            disk: v * 1e9,
            safety: "caution" as const,
          }))
        : [],
  }));
  return next;
};

/** Boxes drawn bigger than their slot, and pairs of boxes on top of each other. */
const faults = (page: Page, boxes: string) =>
  page.locator(boxes).evaluateAll((els) => {
    const all = (els as HTMLElement[]).map((el) => ({
      el,
      r: el.getBoundingClientRect(),
    }));
    const grown = all.filter(
      ({ el, r }) =>
        r.width > parseFloat(el.style.width) + 0.5 ||
        r.height > parseFloat(el.style.height) + 0.5,
    ).length;
    let overlaps = 0;
    all.forEach(({ r: a }, i) =>
      all.slice(i + 1).forEach(({ r: b }) => {
        const w = Math.min(a.right, b.right) - Math.max(a.left, b.left);
        const h = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
        if (w > 0.5 && h > 0.5) overlaps++;
      }),
    );
    return { count: all.length, grown, overlaps };
  });

test("small boxes stay in their slots and never overlap", async ({ page }) => {
  await page.setViewportSize({ width: 1240, height: 780 });
  await page.goto("/");
  await push(page, crowded());
  await page.waitForFunction(() => document.getAnimations().length === 0);
  for (const boxes of [".map > .tile", ".map > .tile:first-child > .kid"]) {
    const found = await faults(page, boxes);
    expect(found.count).toBeGreaterThan(8);
    expect(found).toMatchObject({ grown: 0, overlaps: 0 });
  }
});

test("no tooltip covers a motion; it appears when the motion is over", async ({
  page,
}) => {
  await page.goto("/");
  await page
    .locator('.tile[data-name="Developer"]')
    .hover({ position: { x: 20, y: 20 } });
  await expect(page.locator(".tip")).toBeVisible();
  const next = snap();
  next.explorer.path = "/Users/demo/Developer";
  next.explorer.can_go_up = true;
  next.explorer.rows = [{ ...next.explorer.rows[0], key: "in", name: "src" }];
  await push(page, next);
  await page.waitForSelector(".map.ghost [data-move]");
  // The hand twitches over the box that is still on its way.
  await page.mouse.move(500, 200);
  await page.mouse.move(502, 202);
  await expect(page.locator(".map.ghost")).toHaveCount(1);
  expect(await page.locator(".tip").count()).toBe(0);
  await expect(page.locator(".ghost")).toHaveCount(0);
  await expect(page.locator(".tip")).toContainText("src");
});

test("the box under the pointer does not show through a motion", async ({
  page,
}) => {
  await page.goto("/");
  const next = snap();
  next.explorer.path = "/Users/demo/Developer";
  next.explorer.can_go_up = true;
  next.explorer.rows = [{ ...next.explorer.rows[0], key: "in", name: "src" }];
  await page.mouse.move(2, 2);
  await push(page, next);
  await page.waitForSelector(".map.ghost [data-move]");
  // Hold the motion still, so two pictures of it can be compared.
  await page.evaluate(() => {
    for (const a of document.getAnimations()) {
      a.pause();
      a.currentTime = 150;
    }
  });
  const map = page.locator(".map.ghost");
  const clip = (await map.boundingBox())!;
  const before = await page.screenshot({ clip });
  // Over the new box, whose real self lies finished under the motion.
  await page.mouse.move(clip.x + clip.width / 2, clip.y + clip.height / 2);
  await page.waitForTimeout(300);
  expect((await page.screenshot({ clip })).equals(before)).toBe(true);
  await expect(page.locator(".row.hov")).toHaveCount(0);
  await page.evaluate(() => document.getAnimations().forEach((a) => a.play()));
  await expect(page.locator(".ghost")).toHaveCount(0);
  await expect(page.locator(".tile.hov")).toHaveCount(1);
  await expect(page.locator(".row.hov")).toHaveCount(1);
});
