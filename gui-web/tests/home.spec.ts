import type { Page } from "@playwright/test";
import { expect, homeSnap, push, sent, snap, test } from "./app";
import type { Snapshot } from "../src/types";

async function open(page: Page, s: Snapshot = homeSnap()) {
  await page.goto("/");
  await push(page, s);
}

const folder = (page: Page, name: string) =>
  page.getByRole("button", { name: new RegExp(`^${name}`) });
const reminder = (page: Page, text: string) =>
  page.getByRole("button", { name: new RegExp(text) });
const top = async (page: Page, selector: string) =>
  (await page.locator(selector).boundingBox())!.y;

test("the legend names the slices", async ({ page }) => {
  await open(page);
  const keys = page.locator(".keys");
  await expect(keys).toContainText("your folder 410 GB");
  await expect(keys).toContainText("of it also in snapshots 38.0 GB");
  await expect(keys).toContainText("everything else 464 GB");
  await expect(keys).toContainText("free 120 GB");
  await expect(
    page.getByRole("img", { name: "How the disk is used" }),
  ).toBeVisible();
});

test("one click opens a folder, and a double click only once", async ({
  page,
}) => {
  await open(page);
  await folder(page, "Developer").dblclick();
  expect(await sent(page)).toEqual([{ type: "open_home_folder", id: "h1" }]);
});

test("reminders go to their pages", async ({ page }) => {
  await open(page);
  await reminder(page, "also in snapshots").click();
  await reminder(page, "Docker's disk").click();
  await reminder(page, "To Be Deleted holds").click();
  expect(await sent(page)).toEqual([
    { type: "show", page: "time_machine" },
    { type: "show", page: "docker" },
    { type: "show", page: "tobedeleted" },
  ]);
});

test("with nothing to remind of there are no reminder rows", async ({
  page,
}) => {
  await open(page, homeSnap({ reminders: [], also: 0 }));
  await expect(page.locator(".remind button")).toHaveCount(0);
  await expect(page.locator(".keys")).not.toContainText("also in snapshots");
});

test("the end of a scan moves nothing", async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 700 });
  await open(page, homeSnap({ scanning: true, also: 0 }));
  const line = page.locator(".scanline");
  await expect(line).toContainText("Scanning");
  await expect(line.locator(".spinner")).toBeVisible();
  await expect(page.locator(".keys")).toContainText("not all counted yet");
  const before = await top(page, ".folders");
  await push(page, homeSnap());
  await expect(line).toContainText("Scan complete · 2.1M files");
  await expect(line.locator(".spinner")).toHaveCount(0);
  expect(await top(page, ".folders")).toEqual(before);
});

test("an unknown volume size draws no bar", async ({ page }) => {
  await open(page, homeSnap({ total: 0, free: 0, yours: 0, other: 0 }));
  await expect(page.locator(".scanline")).toBeVisible();
  await expect(page.locator(".disk")).toHaveCount(0);
});

test("the warning counts what could not be read", async ({ page }) => {
  const s = homeSnap({ denied: 214 });
  await open(page, { ...s, status: { ...s.status, fda_missing: true } });
  await expect(page.locator(".warnbar")).toContainText(
    "Full Disk Access is missing: 214 folders could not be read.",
  );
  await push(page, homeSnap({ denied: 1 }));
  await expect(page.locator(".warnbar")).toHaveText(
    "1 folder could not be read.",
  );
});

test("rescan scans everything", async ({ page }) => {
  await open(page);
  await page.getByRole("button", { name: "Rescan" }).click();
  expect(await sent(page)).toEqual([{ type: "rescan", all: true }]);
});

test("the sidebar leads home", async ({ page }) => {
  await open(page, snap());
  await page
    .getByRole("navigation", { name: "Pages" })
    .getByRole("button", { name: "Home" })
    .click();
  expect(await sent(page)).toEqual([{ type: "show", page: "home" }]);
});

test("a folder opened from Home offers the way back", async ({ page }) => {
  const s = snap();
  await open(page, { ...s, explorer: { ...s.explorer, back: "home" } });
  await page.getByRole("button", { name: "← Back to Home" }).click();
  expect(await sent(page)).toEqual([{ type: "show", page: "home" }]);
});

test("a narrow window reaches every reminder", async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 700 });
  const s = homeSnap({ denied: 214 });
  await open(page, { ...s, status: { ...s.status, fda_missing: true } });
  const table = (await page.locator(".folders").boundingBox())!;
  const first = (await page.locator(".remind").boundingBox())!;
  expect(table.y + table.height).toBeLessThanOrEqual(first.y);
  for (const b of await page.locator(".remind button").all()) {
    await b.scrollIntoViewIfNeeded();
    // not 1: a fraction of a pixel is lost to rounding
    await expect(b).toBeInViewport({ ratio: 0.99 });
  }
});
