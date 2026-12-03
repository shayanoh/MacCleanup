import { expect, homeSnap, push, review, sent, snap, test, tray } from "./app";

test("the sidebar lists the pages in the terminal's order", async ({
  page,
}) => {
  await page.goto("/");
  const pages = page.getByRole("navigation", { name: "Pages" });
  await expect(pages.getByRole("button")).toHaveText([
    "Home",
    "Explorer",
    "Leftovers",
    "Uninstall",
    "Caches & Projects",
    "Docker",
    "Time Machine",
    "Runtimes",
    /To Be Deleted/,
  ]);
});

test("Cmd and a digit opens the page at that place", async ({ page }) => {
  await page.goto("/");
  await page.keyboard.press("Meta+6");
  await page.keyboard.press("Meta+9");
  // Typing in a filter does not keep the page from changing.
  await page.getByRole("searchbox", { name: "Filter" }).focus();
  await page.keyboard.press("Meta+1");
  expect(await sent(page)).toEqual([
    { type: "show", page: "docker" },
    { type: "show", page: "tobedeleted" },
    { type: "show", page: "home" },
  ]);
});

test("Cmd+D reviews, only when something is marked", async ({ page }) => {
  await page.goto("/");
  await push(page, snap({ tray: tray({ marked: 0 }) }));
  await page.keyboard.press("Meta+d");
  expect(await sent(page)).toEqual([]);
  await push(page, snap({ tray: tray({ marked: 2 }) }));
  await page.keyboard.press("Meta+d");
  expect(await sent(page)).toEqual([{ type: "open_review" }]);
});

test("Cmd+R rescans the folder, or everything", async ({ page }) => {
  await page.goto("/");
  await page.keyboard.press("Meta+r");
  await page.keyboard.press("Shift+Meta+r");
  await push(page, homeSnap());
  await page.keyboard.press("Meta+r");
  expect(await sent(page)).toEqual([
    { type: "rescan", all: false },
    { type: "rescan", all: true },
    { type: "rescan", all: true },
  ]);
});

test("Cmd+F goes to the filter box", async ({ page }) => {
  await page.goto("/");
  await page.keyboard.press("Meta+f");
  await expect(page.getByRole("searchbox", { name: "Filter" })).toBeFocused();
});

test("with a dialog open no shortcut does anything", async ({ page }) => {
  await page.goto("/");
  await push(page, snap({ tray: tray({ marked: 2 }), dialog: review() }));
  for (const key of ["Meta+6", "Meta+d", "Meta+r", "Meta+f"])
    await page.keyboard.press(key);
  const commands = (await sent(page)) ?? [];
  expect(commands.filter((c) => c.type !== "commands_shown")).toEqual([]);
});

test("the To Be Deleted badge counts and sizes what waits", async ({
  page,
}) => {
  await page.goto("/");
  const item = {
    id: "0:0",
    name: "a",
    original: "/Users/demo/a",
    size: 1,
    disk: 1,
    deleted_at: 0,
  };
  const s = snap();
  await push(page, {
    ...s,
    gauge: { ...s.gauge, pending: 8e9 },
    held: { items: [item, { ...item, id: "0:1" }], disk: 8e9 },
  });
  await expect(page.getByTitle("Waiting to be deleted")).toHaveText(
    "2 · 8.0 GB",
  );
});
