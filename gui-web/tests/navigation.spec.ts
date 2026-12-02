import type { Page } from "@playwright/test";
import { move } from "../src/navigate";
import { expect, push, sent, snap, test } from "./app";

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
  await page.waitForTimeout(400);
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
  expect(await sent(page)).toEqual([]);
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
