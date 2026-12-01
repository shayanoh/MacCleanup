import { expect, test } from "@playwright/test";
import type { Snapshot } from "../src/types";

declare global {
  interface Window {
    __pwned?: number;
  }
}

test("the page is served with the app's content security policy", async ({
  page,
}) => {
  const response = await page.goto("/");
  expect(response?.headers()["content-security-policy"]).toContain(
    "default-src 'self'",
  );
});

test("shows the rows of a snapshot", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByText("notes.txt")).toBeVisible();
  await expect(page.getByRole("button", { name: "docs" })).toBeVisible();
  await expect(page.getByText("/Users/demo")).toBeVisible();
});

test("clicking a folder sends open_folder with its id and nothing else", async ({
  page,
}) => {
  await page.goto("/");
  await page.getByRole("button", { name: "docs" }).click();
  expect(await page.evaluate(() => window.__fake?.sent)).toEqual([
    { type: "open_folder", id: "1:0" },
  ]);
});

test("ticking a row asks to toggle its mark on the explorer page", async ({
  page,
}) => {
  await page.goto("/");
  await page.getByLabel("mark notes.txt").check();
  expect(await page.evaluate(() => window.__fake?.sent)).toEqual([
    { type: "toggle_mark", page: "explorer", id: "1:1" },
  ]);
});

test("a refused command shows the reason", async ({ page }) => {
  await page.goto("/");
  await page.evaluate(() => window.__fake?.failNext("that is protected"));
  await page.getByLabel("mark notes.txt").check();
  await expect(page.getByRole("alert")).toHaveText("that is protected");
});

test("a file name with markup is shown as text and runs nothing", async ({
  page,
}) => {
  await page.goto("/");
  const evil = "<img src=x onerror=window.__pwned=1>";
  await page.evaluate((name) => {
    const snap: Snapshot = {
      seq: 2,
      screen: "explorer",
      free_now: 0,
      notice: name,
      dialog: null,
      explorer: {
        path: name,
        can_go_up: false,
        scanning: false,
        total_rows: 1,
        rows: [
          {
            id: "2:0",
            name,
            is_dir: false,
            size: 1,
            disk: 1,
            frees: 1,
            mtime: 0,
            mark: "unmarked",
            queued: false,
          },
        ],
      },
    };
    window.__fake?.push(snap);
  }, evil);
  await expect(
    page.getByRole("cell", { name: evil, exact: true }),
  ).toBeVisible();
  await expect(page.locator("img")).toHaveCount(0);
  expect(await page.evaluate(() => window.__pwned)).toBeUndefined();
});
