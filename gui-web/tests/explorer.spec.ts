import { acted, expect, push, sent, snap, test, tray } from "./app";

declare global {
  interface Window {
    __pwned?: number;
  }
}

const row = (page: import("@playwright/test").Page, name: string) =>
  page.locator(`.row[data-name="${name}"]`);
const tile = (page: import("@playwright/test").Page, name: string) =>
  page.locator(`.tile[data-name="${name}"]`);

test("the page is served with the app's content security policy", async ({
  page,
}) => {
  const response = await page.goto("/");
  expect(response?.headers()["content-security-policy"]).toContain(
    "default-src 'self'",
  );
});

test("shows the rows of a snapshot in the list and the treemap", async ({
  page,
}) => {
  await page.goto("/");
  await expect(row(page, "notes.txt")).toBeVisible();
  await expect(tile(page, "Developer")).toBeVisible();
  await expect(tile(page, "Developer").locator(".kid")).toHaveCount(2);
  await expect(page.getByText("/Users/demo", { exact: true })).toBeVisible();
});

test("double click opens a folder by its id and nothing else", async ({
  page,
}) => {
  await page.goto("/");
  await row(page, "Developer").dblclick();
  expect(await sent(page)).toContainEqual({ type: "open_folder", id: "1:0" });
});

test("ticking a row asks to toggle its mark; the box waits for the answer", async ({
  page,
}) => {
  await page.goto("/");
  const box = page.getByLabel("Mark notes.txt");
  await box.click();
  expect(await sent(page)).toEqual([
    { type: "toggle_mark", page: "explorer", id: "1:3" },
  ]);
  await expect(box).not.toBeChecked();
  await expect(page.getByLabel("Mark Library")).toBeDisabled();
});

test("headers sort and show the direction; the filter is debounced", async ({
  page,
}) => {
  await page.goto("/");
  await expect(
    page.getByRole("columnheader", { name: "On disk" }),
  ).toHaveAttribute("aria-sort", "descending");
  await page.getByRole("columnheader", { name: "Name" }).click();
  await page.getByLabel("Filter").pressSequentially("dev", { delay: 20 });
  await expect
    .poll(() => sent(page))
    .toEqual([
      { type: "set_sort", by: "name" },
      { type: "set_filter", text: "dev" },
    ]);
});

test("hovering a row lights its tile and the other way, without scrolling", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1240, height: 520 });
  await page.goto("/");
  // A tile still settling in makes Playwright retry, and a retry scrolls.
  await page.waitForFunction(
    () =>
      document.querySelector(".map.in") &&
      document.getAnimations().length === 0,
  );
  await row(page, "Developer").hover();
  await expect(tile(page, "Developer")).toHaveClass(/hov/);
  const scroll = page.locator(".scroll");
  await scroll.evaluate((el) => (el.scrollTop = 0));
  await tile(page, ".cargo").hover({ position: { x: 5, y: 5 } });
  await expect(row(page, ".cargo")).toHaveClass(/hov/);
  expect(await scroll.evaluate((el) => el.scrollTop)).toBe(0);
  await page.mouse.move(2, 2);
  await expect(page.locator(".hov")).toHaveCount(0);
});

test("selecting opens the inspector; it survives new row ids", async ({
  page,
}) => {
  await page.goto("/");
  await row(page, ".cargo").click();
  const details = page.getByRole("complementary", { name: "Details" });
  await expect(details.getByRole("heading", { name: ".cargo" })).toBeVisible();
  const next = snap();
  next.explorer.rows = next.explorer.rows.map((r, i) => ({
    ...r,
    id: `2:${i}`,
  }));
  await push(page, next);
  await details.getByRole("button", { name: "Mark for cleanup" }).click();
  expect(await acted(page)).toEqual([
    { type: "toggle_mark", page: "explorer", id: "2:2" },
  ]);
});

test("keyboard: arrows move, space marks, enter opens", async ({ page }) => {
  await page.goto("/");
  await row(page, "Developer").focus();
  await page.keyboard.press("Enter");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press(" ");
  expect(await sent(page)).toEqual([
    { type: "open_folder", id: "1:0" },
    { type: "toggle_mark", page: "explorer", id: "1:2" },
  ]);
});

test("the tray shows what you get back and opens the review", async ({
  page,
}) => {
  await page.goto("/");
  await push(page, snap({ tray: tray({ marked: 2, frees: 30_000_000_000 }) }));
  const region = page.getByRole("region", { name: "Selection" });
  await expect(region).toContainText("+30.0 GB");
  await expect(region).toContainText("becomes 150 GB");
  await region.getByRole("button", { name: "Review" }).click();
  expect(await sent(page)).toEqual([{ type: "open_review" }]);
});

test("bars keep the selection, and the theme is remembered", async ({
  page,
}) => {
  await page.goto("/");
  await row(page, ".cargo").click();
  await page.getByRole("button", { name: "Bars" }).click();
  await expect(page.locator('.bar-row[data-name=".cargo"]')).toHaveClass(/sel/);
  await page.getByRole("button", { name: "Day" }).click();
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
});

test("a refused command shows the reason", async ({ page }) => {
  await page.goto("/");
  await page.evaluate(() => window.__fake?.failNext("that is protected"));
  await page.getByLabel("Mark notes.txt").click();
  await expect(page.getByRole("alert")).toHaveText("that is protected");
});

test("a file name with markup is shown as text and runs nothing", async ({
  page,
}) => {
  await page.goto("/");
  const evil = "<img src=x onerror=window.__pwned=1>";
  const s = snap({ notice: evil });
  s.explorer.path = evil;
  s.explorer.rows = [{ ...s.explorer.rows[0], name: evil }];
  await push(page, s);
  await expect(page.getByRole("status").first()).toHaveText(evil);
  await expect(page.locator(".row .t")).toHaveText(evil);
  await expect(page.locator("img")).toHaveCount(0);
  expect(await page.evaluate(() => window.__pwned)).toBeUndefined();
});

test("two names that look the same are two rows, selected one at a time", async ({
  page,
}) => {
  await page.goto("/");
  const s = snap();
  const base = s.explorer.rows[0];
  s.explorer.rows = ["x", "y"].map((key, i) => ({
    ...base,
    id: `9:${i}`,
    key,
    name: "a\ufffd",
    kids: [base.kids[0], base.kids[0]],
  }));
  await push(page, s);
  const rows = page.locator(".row[data-name]");
  await expect(rows).toHaveCount(2);
  await rows.nth(1).click();
  await expect(rows.nth(0)).not.toHaveClass(/sel/);
  await expect(page.locator(".tile.sel")).toHaveCount(1);
  await page.getByRole("button", { name: "Mark for cleanup" }).click();
  expect(await acted(page)).toEqual([
    { type: "toggle_mark", page: "explorer", id: "9:1" },
  ]);
});

test("a filter typed just before leaving a folder is not sent to the next", async ({
  page,
}) => {
  await page.goto("/");
  await page.getByLabel("Filter").fill("dev");
  // Without Playwright's waits before a click, which in WebKit outlast the
  // filter's 150 ms delay: the text is then rightly sent before the folder is
  // left.
  await row(page, "Developer").dispatchEvent("dblclick");
  await page.waitForTimeout(300);
  expect(await sent(page)).toContainEqual(
    expect.objectContaining({ type: "open_folder" }),
  );
  expect(await sent(page)).not.toContainEqual({
    type: "set_filter",
    text: "dev",
  });
});

test("the web view's menu is cancelled except in text fields", async ({
  page,
}) => {
  await page.goto("/");
  const cancelled = (selector: string) =>
    page
      .locator(selector)
      .first()
      .evaluate((el) => {
        const e = new MouseEvent("contextmenu", {
          bubbles: true,
          cancelable: true,
        });
        el.dispatchEvent(e);
        return e.defaultPrevented;
      });
  expect(await cancelled(".side")).toBe(true);
  expect(await cancelled(".table .row .name")).toBe(true);
  expect(await cancelled(".table .row .chk")).toBe(true);
  expect(await cancelled("input[type=search]")).toBe(false);
});

test("the disk access warning and the rescan buttons", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByText("Full Disk Access is missing")).toHaveCount(0);
  await push(page, snap({ status: { ...snap().status, fda_missing: true } }));
  await expect(page.getByText("Full Disk Access is missing")).toBeVisible();
  await page.getByRole("button", { name: "Rescan", exact: true }).click();
  await page.getByRole("button", { name: "Rescan all" }).click();
  expect(await sent(page)).toEqual([
    { type: "rescan", all: false },
    { type: "rescan", all: true },
  ]);
});

test("the sidebar says what was free at start, under what is free now", async ({
  page,
}) => {
  await page.goto("/");
  const s = snap();
  await push(page, { ...s, gauge: { ...s.gauge, free_start: 118e9 } });
  const gauge = page.getByLabel("Free space");
  await expect(gauge).toContainText("118 GB free at start");
  const now = (await gauge.locator(".big").boundingBox())!;
  const start = (await gauge.getByText("free at start").boundingBox())!;
  expect(start.y).toBeGreaterThanOrEqual(now.y + now.height - 1);
});

const many = () => {
  const s = snap();
  const first = s.explorer.rows[0];
  const rows = Array.from({ length: 40 }, (_, i) => ({
    ...first,
    id: `9:${i}`,
    key: `k${i}`,
    name: `folder-${i}`,
  }));
  return { ...s, explorer: { ...s.explorer, rows, total_rows: 40 } };
};

test("the graph and column headers stay while the folder list scrolls", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1240, height: 700 });
  await page.goto("/");
  await push(page, many());
  const map = page.locator(".pinned .map");
  const head = page.getByRole("columnheader", { name: "Name" });
  const top = async () => [
    (await map.boundingBox())!.y,
    (await head.boundingBox())!.y,
  ];
  const before = await top();
  const last = page.locator('.row[data-name="folder-39"]');
  await last.scrollIntoViewIfNeeded();
  await expect(last).toBeInViewport();
  expect(await top()).toEqual(before);
  expect(
    await page.locator(".list .scroll").evaluate((el) => el.scrollTop),
  ).toBeGreaterThan(0);
});

test("the explorer's graph can be hidden and stays so", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Hide", exact: true }).click();
  await expect(page.locator(".pinned .map")).toHaveCount(0);
  await page.reload();
  await expect(page.locator(".pinned")).toBeVisible();
  await expect(page.locator(".pinned .map")).toHaveCount(0);
  await page.getByRole("button", { name: "Treemap" }).click();
  await expect(page.locator(".pinned .map")).toBeVisible();
});

const spaceOf = (key: string, complete = true) => ({
  key,
  frees_now: 7e9,
  snapshots: 3e9,
  shared_outside: 2e9,
  shared_inside: 1e9,
  saved: 4e9,
  complete,
});

test("a selected row is looked into, and let go again", async ({ page }) => {
  await page.goto("/");
  const info = page.getByRole("button", { name: "Details of .cargo" });
  await info.click();
  await info.click();
  expect(await sent(page)).toEqual([
    { type: "inspect", id: "1:2" },
    { type: "inspect", id: null },
  ]);
});

test("the details say where the space would go", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Details of .cargo" }).click();
  const s = snap();
  const details = page.getByRole("complementary", { name: "Details" });
  await push(page, {
    ...s,
    explorer: { ...s.explorer, detail: spaceOf("Library") },
  });
  // Another row's figures are never shown.
  await expect(details.getByText("Frees now")).toHaveCount(0);
  await push(page, {
    ...s,
    explorer: { ...s.explorer, detail: spaceOf(".cargo") },
  });
  for (const [name, figure] of [
    ["Frees now", "7.0 GB"],
    ["Held by snapshots", "3.0 GB"],
    ["Shared elsewhere, stays", "2.0 GB"],
    ["Shared inside", "1.0 GB"],
    ["Saved by cloning", "4.0 GB"],
  ])
    await expect(
      details.locator(".figures div", { hasText: name }),
    ).toContainText(figure);
  await expect(details.getByText("Still scanning")).toHaveCount(0);
  await push(page, {
    ...s,
    explorer: { ...s.explorer, detail: spaceOf(".cargo", false) },
  });
  await expect(details.getByText("Still scanning")).toBeVisible();
});

test("the folder's totals count and size it, and the scan counts files", async ({
  page,
}) => {
  await page.goto("/");
  const stats = page.locator(".pinned .stats");
  await expect(stats).toContainText("4 items");
  await expect(stats).toContainText("97.0 GBof files");
  const s = snap();
  await push(page, {
    ...s,
    status: { ...s.status, scanning: true, files: 1200 },
    explorer: { ...s.explorer, scanning: true },
  });
  await expect(page.locator(".top")).toContainText("Scanning… 1200 files");
  // Beside the path, where its coming and going moves nothing.
  await expect(stats).not.toContainText("Scanning");
});

test("a bar says in full what it stands for", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Bars" }).click();
  await expect(page.locator('.bar-row[data-name=".cargo"]')).toHaveAttribute(
    "title",
    ".cargo\n12.0 GB, 12.0 GB on disk, 12% of this folder",
  );
});

test("the smallest window keeps the toolbar, totals, list and sidebar usable", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 600 });
  await page.goto("/");
  await push(page, many());
  await page.getByRole("button", { name: "Details of folder-0" }).click();
  const main = (await page.locator(".main").boundingBox())!;
  for (const name of ["Rescan all", "Treemap", "Hide"]) {
    const box = (await page
      .getByRole("button", { name, exact: true })
      .boundingBox())!;
    expect(box.x + box.width, name).toBeLessThanOrEqual(main.x + main.width);
  }
  for (const span of await page.locator(".pinned .stats > span").all())
    expect((await span.boundingBox())!.height).toBeLessThan(40);
  // Rows are on screen, not pushed below the window.
  await expect(page.locator('.row[data-name="folder-1"]')).toBeInViewport({
    ratio: 1,
  });
  await expect(
    page.getByRole("button", { name: /To Be Deleted/ }),
  ).toBeInViewport({ ratio: 1 });
});

for (const [width, opened] of [
  [1100, false],
  [1100, true],
  [1240, true],
] as const)
  test(`a scan moves nothing (${width}, details ${opened})`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 700 });
    await page.goto("/");
    if (opened)
      await page.getByRole("button", { name: "Details of .cargo" }).click();
    // The details pane slides in: measure once everything is still.
    await page.waitForFunction(() => document.getAnimations().length === 0);
    const places = async () => [
      (await page.locator(".main > .top").boundingBox())!.height,
      (await page.locator(".pinned").boundingBox())!.y,
    ];
    const before = await places();
    const s = snap();
    await push(page, {
      ...s,
      status: { ...s.status, scanning: true, files: 123_456_789 },
      explorer: { ...s.explorer, scanning: true },
    });
    const note = page.locator(".scanning");
    await expect(note).toBeInViewport({ ratio: 1 });
    expect(await places()).toEqual(before);
    // And it covers no button.
    const words = (await note.boundingBox())!;
    for (const name of ["Rescan", "Rescan all", "Up"]) {
      const box = (await page
        .getByRole("button", { name, exact: true })
        .boundingBox())!;
      const apart =
        words.x >= box.x + box.width ||
        box.x >= words.x + words.width ||
        words.y >= box.y + box.height ||
        box.y >= words.y + words.height;
      expect(apart, name).toBe(true);
    }
  });

test("a large badge does not make To Be Deleted taller", async ({ page }) => {
  await page.goto("/");
  const held = page.getByRole("button", { name: /To Be Deleted/ });
  const home = page.getByRole("button", { name: "Home", exact: true });
  const s = snap();
  const item = {
    id: "0:0",
    name: "a",
    original: "/a",
    size: 1,
    disk: 1,
    deleted_at: 0,
  };
  await push(page, {
    ...s,
    gauge: { ...s.gauge, pending: 1000e9 },
    held: {
      items: Array(1234)
        .fill(item)
        .map((x, i) => ({ ...x, id: `0:${i}` })),
      disk: 1000e9,
    },
  });
  await expect(held).toContainText("1234 ·");
  expect((await held.boundingBox())!.height).toBe(
    (await home.boundingBox())!.height,
  );
});
