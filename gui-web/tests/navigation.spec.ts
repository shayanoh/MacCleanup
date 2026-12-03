import type { Page } from "@playwright/test";
import { move } from "../src/navigate";
import { acted, expect, push, sent, snap, test } from "./app";

const row = (page: Page, name: string) =>
  page.locator(`.row[data-name="${name}"]`);
const tile = (page: Page, name: string) =>
  page.locator(`.tile[data-name="${name}"]`);
const details = (page: Page) =>
  page.getByRole("complementary", { name: "Details" }).getByRole("heading");

/** The page after the session went one folder down. */
const inside = () => {
  const next = snap();
  next.explorer.path = "/Users/demo/Developer";
  next.explorer.can_go_up = true;
  next.explorer.rows = next.explorer.rows
    .slice(3)
    .map((r, i) => ({ ...r, id: `2:${i}`, key: `in/${r.name}` }));
  return next;
};

test("a move is into a child, up to a parent, or neither", () => {
  expect(move("/a", "/a/b/c")).toEqual({ into: true, child: "b" });
  expect(move("/a/b", "/a")).toEqual({ into: false, child: "b" });
  expect(move("/", "/a")).toEqual({ into: true, child: "a" });
  expect(move("/a", "/ab")).toBeNull();
  expect(move("/a", "/a")).toBeNull();
});

test("the name opens the folder at once and shows no details", async ({
  page,
}) => {
  await page.goto("/");
  await row(page, "Developer")
    .getByRole("button", { name: "Developer", exact: true })
    .click();
  await page.waitForTimeout(600);
  await expect(details(page)).toHaveCount(0);
  expect(await sent(page)).toEqual([{ type: "open_folder", id: "1:0" }]);
});

test("a double click opens without the details flashing, in every view", async ({
  page,
}) => {
  await page.goto("/");
  await page.evaluate(() => {
    const seen = new MutationObserver(() => {
      if (document.querySelector(".inspector .in"))
        document.body.dataset.flashed = "yes";
    });
    seen.observe(document.body, { subtree: true, childList: true });
  });
  const open = { type: "open_folder", id: "1:0" };
  await row(page, "Developer").dblclick({ position: { x: 600, y: 20 } });
  await tile(page, "Developer").dblclick({ position: { x: 20, y: 20 } });
  await page.getByRole("button", { name: "Bars" }).click();
  await page.locator('.bar-row[data-name="Developer"]').dblclick();
  await page.waitForTimeout(600);
  expect(await sent(page)).toEqual([open, open, open]);
  await expect(page.locator("body")).not.toHaveAttribute("data-flashed");
});

test("a slow double click, at a hand's pace, shows no details either", async ({
  page,
}) => {
  await page.goto("/");
  await row(page, "Developer").hover({ position: { x: 600, y: 20 } });
  await page.mouse.down();
  await page.mouse.up();
  // Longer than a hasty wait, with room under 500 ms on a busy machine.
  await page.waitForTimeout(330);
  await expect(details(page)).toHaveCount(0);
  await page.mouse.down({ clickCount: 2 });
  await page.mouse.up({ clickCount: 2 });
  await page.waitForTimeout(600);
  await expect(details(page)).toHaveCount(0);
  expect(await sent(page)).toEqual([{ type: "open_folder", id: "1:0" }]);
});

test("the row and its i button show and hide the details", async ({ page }) => {
  await page.goto("/");
  const info = page.getByRole("button", { name: "Details of Developer" });
  await info.click();
  await expect(details(page)).toHaveText("Developer");
  await info.click();
  await expect(details(page)).toHaveCount(0);
  await row(page, "Developer").click({ position: { x: 600, y: 20 } });
  await expect(details(page)).toHaveText("Developer");
  await expect(row(page, "Developer")).toHaveCSS("cursor", "pointer");
  expect(await acted(page)).toEqual([]);
});

test("up is offered above and in the list header", async ({ page }) => {
  await page.goto("/");
  await expect(
    page.getByRole("button", { name: "Go up a folder" }),
  ).toHaveCount(0);
  await push(page, inside());
  await page.getByRole("button", { name: "Go up a folder" }).click();
  await page.getByRole("button", { name: "Up", exact: true }).click();
  expect(await sent(page)).toEqual([{ type: "up" }, { type: "up" }]);
});

test("changing folder moves the old picture out, then drops it", async ({
  page,
}) => {
  await page.goto("/");
  await expect(tile(page, "Developer")).toBeVisible();
  await push(page, inside());
  await expect(page.locator(".ghost")).toHaveCount(2);
  // The copy is of the folder just left.
  await expect(page.locator(".table.ghost")).toContainText("Developer");
  await expect(page.locator(".ghost")).toHaveCount(0);
  await push(page, snap({ seq: 3 }));
  await expect(page.locator(".ghost")).toHaveCount(2);
  await expect(page.locator(".ghost")).toHaveCount(0);
});

test("going in, the inner boxes become the new ones; going up, back", async ({
  page,
}) => {
  await page.goto("/");
  await expect(tile(page, "Developer").locator(".kid")).toHaveCount(2);
  const kid = await tile(page, "Developer").evaluate((el) => {
    const k = el.querySelector<HTMLElement>('.kid[data-kid="target"]')!;
    const px = parseFloat;
    return {
      left: px(el.style.left) + px(k.style.left),
      width: px(k.style.width),
    };
  });
  const next = inside();
  next.explorer.rows = ["target", "new.bin"].map((name, i) => ({
    ...snap().explorer.rows[0],
    id: `2:${i}`,
    key: `in/${name}`,
    name,
    kids: [],
  }));
  /** The boxes in motion, held still, with where each starts and ends. */
  const scene = async () => {
    await page.waitForSelector(".map.ghost [data-move]");
    return page.evaluate(() =>
      [...document.querySelectorAll<HTMLElement>(".map.ghost [data-move]")].map(
        (el) => {
          const a = el.getAnimations()[0];
          const frames = a.effect!.getComputedTiming();
          const keys = (a.effect as KeyframeEffect).getKeyframes();
          const end = keys[keys.length - 1];
          return {
            role: el.dataset.move,
            text: el.textContent!.trim(),
            from: parseFloat(keys[0].left as string),
            to: parseFloat(end.left as string),
            width: parseFloat(keys[0].width as string),
            endWidth: parseFloat(end.width as string),
            ms: frames.duration,
          };
        },
      ),
    );
  };
  await push(page, next);
  const down = await scene();
  const became = down.find((m) => m.role === "become")!;
  expect(became.text).toContain("target");
  expect(became.from).toBeCloseTo(kid.left, 0);
  expect(became.width).toBeCloseTo(kid.width, 0);
  expect(became.ms).toBe(600);
  const count = (list: typeof down, role: string) =>
    list.filter((m) => m.role === role).length;
  // target is shared, new.bin is new, the other outer boxes leave.
  expect(count(down, "become")).toBe(1);
  expect(count(down, "was")).toBe(1);
  expect(count(down, "arrive")).toBe(1);
  expect(count(down, "folder")).toBe(1);
  expect(count(down, "leave")).toBeGreaterThan(0);
  await expect(page.locator(".ghost")).toHaveCount(0);

  await push(page, snap({ seq: 3 }));
  const back = await scene();
  const closes = back.find((m) => m.role === "become")!;
  expect(closes.to).toBeCloseTo(kid.left, 0);
  expect(closes.endWidth).toBeCloseTo(kid.width, 0);
  expect(count(back, "leave")).toBe(1);
  await expect(page.locator(".ghost")).toHaveCount(0);
  await expect(tile(page, "Developer")).toBeVisible();
});

test("a box with nothing drawn inside still opens", async ({ page }) => {
  await page.goto("/");
  const next = inside();
  next.explorer.path = "/Users/demo/Library";
  await push(page, next);
  await page.waitForSelector('.map.ghost [data-move="arrive"]');
  await expect(page.locator('.map.ghost [data-move="folder"]')).toHaveCount(1);
  await expect(page.locator('.map.ghost [data-move="become"]')).toHaveCount(0);
  await expect(page.locator(".ghost")).toHaveCount(0);
});

test("leaving with the sidebar open lands the boxes where they belong", async ({
  page,
}) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Details of Developer" }).click();
  await page.waitForTimeout(400);
  await push(page, inside());
  await page.waitForSelector('.map.ghost [data-move="arrive"]');
  const off = await page.evaluate(() => {
    const ends = [
      ...document.querySelectorAll<HTMLElement>(
        '.map.ghost [data-move="arrive"]',
      ),
    ].map((el) => {
      const keys = (
        el.getAnimations()[0].effect as KeyframeEffect
      ).getKeyframes();
      return parseFloat(keys[keys.length - 1].width as string);
    });
    return ends;
  });
  await expect(page.locator(".ghost")).toHaveCount(0);
  const widths = await page
    .locator(".map:not(.bars) > .tile")
    .evaluateAll((els) =>
      els.map((e) => parseFloat((e as HTMLElement).style.width)),
    );
  expect(off).toEqual(widths);
});

test("a second move during the first leaves nothing behind", async ({
  page,
}) => {
  await page.goto("/");
  await push(page, inside());
  await push(page, snap({ seq: 3 }));
  await page.waitForTimeout(200);
  await push(page, { ...inside(), seq: 4 });
  await expect(page.locator(".ghost")).toHaveCount(0);
  await expect(page.locator(".app.still")).toHaveCount(0);
  await expect(page.locator(".map.gliding")).toHaveCount(0);
  const busy = inside();
  busy.seq = 5;
  busy.explorer.scanning = true;
  await push(page, busy);
  await expect(page.locator(".map.gliding")).toHaveCount(1);
});

test("a shared box never shows its two names at once", async ({ page }) => {
  await page.goto("/");
  const next = inside();
  next.explorer.rows = [{ ...next.explorer.rows[0], name: "target" }];
  await push(page, next);
  await page.waitForSelector('.map.ghost [data-move="was"]');
  const worst = await page.evaluate(() => {
    const names = ["was", "become"].map((role) =>
      document.querySelector(`.map.ghost [data-move="${role}"] > :not(.kid)`)!,
    );
    let both = 0;
    for (let t = 0; t <= 600; t += 20) {
      for (const a of document.getAnimations()) {
        a.pause();
        a.currentTime = t;
      }
      const [x, y] = names.map((n) => Number(getComputedStyle(n).opacity));
      both = Math.max(both, Math.min(x, y));
    }
    document.getAnimations().forEach((a) => a.play());
    return both;
  });
  expect(worst).toBeLessThan(0.01);
});

test("a longer new list does not show before it slides in", async ({
  page,
}) => {
  await page.goto("/");
  const next = inside();
  next.explorer.rows = Array.from({ length: 12 }, (_, i) => ({
    ...snap().explorer.rows[3],
    id: `2:${i}`,
    key: `in/${i}`,
    name: `file ${i}`,
  }));
  // Watch every frame from the change until the slide runs.
  await page.evaluate(() => {
    const look = () => {
      const old = document.querySelector(".table.ghost");
      const live = document.querySelector<HTMLElement>(".table:not(.ghost)")!;
      if (old && live.getAnimations().length === 0)
        document.body.dataset.bare = "yes";
      requestAnimationFrame(look);
    };
    requestAnimationFrame(look);
  });
  await push(page, next);
  await expect(page.locator(".table.ghost")).toHaveCount(1);
  await expect(page.locator(".ghost")).toHaveCount(0);
  await expect(page.locator("body")).not.toHaveAttribute("data-bare");
});

test("nothing moves when animation is off", async ({ page }) => {
  await page.goto("/");
  await push(page, snap({ animate: false }));
  await push(page, { ...inside(), animate: false, seq: 3 });
  await expect(page.locator(".ghost")).toHaveCount(0);
});

test("a hovered box keeps its ring; the selected one looks different", async ({
  page,
}) => {
  await page.goto("/");
  const look = (name: string) =>
    tile(page, name).evaluate((el) => [
      getComputedStyle(el).boxShadow,
      getComputedStyle(el).filter,
    ]);
  await tile(page, ".cargo").hover({ position: { x: 20, y: 90 } });
  await page.waitForTimeout(600);
  const [ring, filter] = await look(".cargo");
  expect(ring).toContain("0px 0px 0px 2px inset");
  expect(filter).toBe("none");
  await page.getByRole("button", { name: "Details of Developer" }).click();
  await page.waitForTimeout(600);
  const [chosen] = await look("Developer");
  expect(chosen).toContain("0px 0px 0px 3px inset");
});

test("the sidebar says how much waits to be deleted", async ({ page }) => {
  await page.goto("/");
  const entry = page.getByRole("button", { name: /^To Be Deleted/ });
  const empty = snap();
  empty.gauge.pending = 0;
  await push(page, empty);
  await expect(entry.locator(".badge")).toHaveCount(0);
  const next = snap();
  next.gauge.pending = 4096;
  await push(page, next);
  await expect(entry.locator(".badge")).toHaveText("4.1 KB");
  await expect(page.locator(".nav button svg")).toHaveCount(9);
});
