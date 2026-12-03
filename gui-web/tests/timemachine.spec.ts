import type { Page } from "@playwright/test";
import { expect, push, sent, snap, snapRow, test, tmSnap, tray } from "./app";
import type { Snapshot } from "../src/types";

async function open(page: Page, s: Snapshot = tmSnap()) {
  await page.goto("/");
  await push(page, s);
}

const row = (page: Page, name: string) =>
  page.locator(`.snaps .row[data-name="${name}"]`);
const OLD = "2026-12-01 09:00:12";
const NEW = "2026-12-02 09:00:40";
const SYSTEM = "com.apple.os.update-3D4C8E1F9A";
const toggle = (id: string) => ({
  type: "toggle_mark",
  page: "time_machine",
  id,
});

test("columns and rows", async ({ page }) => {
  await open(page);
  await expect(page.getByRole("columnheader")).toHaveText([
    "Snapshot",
    "Frees (about)",
    "Kind",
  ]);
  await expect(row(page, OLD)).toContainText("Time Machine");
  await expect(row(page, OLD)).toHaveRole("row");
  await expect(page.locator(".snaps .card .row")).toHaveCount(3);
  await expect(page.locator(".headline")).toContainText("2 snapshots");
  await expect(page.locator(".alsoline")).toContainText("also in snapshots");
  await expect(page.locator(".stats.steady")).toContainText("120 GB");
  await expect(page.locator(".stats.steady")).toContainText("118 GB");
});

test("a row or its box toggles the mark once", async ({ page }) => {
  await open(page);
  await row(page, OLD).locator(".name").dblclick();
  await page.getByRole("checkbox", { name: `Mark ${NEW}` }).click();
  expect(await sent(page)).toEqual([toggle("s1"), toggle("s2")]);
});

test("keys mark and move", async ({ page }) => {
  await open(page);
  await row(page, OLD).focus();
  await page.keyboard.press(" ");
  await page.keyboard.press("ArrowDown");
  await expect(row(page, NEW)).toBeFocused();
  await page.keyboard.press("Enter");
  expect(await sent(page)).toEqual([toggle("s1"), toggle("s2")]);
});

test("a system snapshot offers nothing", async ({ page }) => {
  await open(page);
  const system = row(page, SYSTEM);
  await expect(system).toHaveClass(/system/);
  await expect(system.getByRole("checkbox")).toHaveCount(0);
  await expect(system.getByRole("button")).toHaveCount(0);
  await system.click();
  expect(await sent(page)).toEqual([]);
});

test("the band states the wanted outcome", async ({ page }) => {
  await open(page);
  const all = page.getByRole("checkbox", {
    name: "Mark every Time Machine snapshot",
  });
  await all.click();
  await push(page, tmSnap({ marked: 1 }));
  await expect(all).toHaveJSProperty("indeterminate", true);
  await all.click();
  await push(page, tmSnap({ marked: 2 }));
  await expect(all).toBeChecked();
  await all.click();
  expect(await sent(page)).toEqual([
    { type: "mark_snapshots", marked: true },
    { type: "mark_snapshots", marked: true },
    { type: "mark_snapshots", marked: false },
  ]);
});

test("measure one or all, without marking", async ({ page }) => {
  await open(page);
  await row(page, NEW).getByRole("button", { name: "Measure" }).dblclick();
  await page.getByRole("button", { name: "Measure all" }).click();
  await page.getByRole("button", { name: "Rescan" }).click();
  expect(await sent(page)).toEqual([
    { type: "measure", id: "s2" },
    { type: "measure", id: null },
    { type: "rescan", all: true },
  ]);
});

const measuring = tmSnap({
  work: { phase: "measuring 1 of 2 · 42s", done: 0, total: 0 },
  rows: [
    snapRow("s1", OLD, { state: "measuring", text: "120k files, 1.4 GB" }),
    snapRow("s2", NEW, { state: "queued", text: "queued" }),
  ],
});
const measured = tmSnap({
  headline:
    "measured 1 of 2: about 730 MB - 1.2 GB added up; deleting them can free more (data two share is in neither)",
  rows: [
    snapRow("s1", OLD, { state: "measured", text: "730 MB - 1.2 GB" }),
    snapRow("s2", NEW),
  ],
});

test("measuring, queued and measured", async ({ page }) => {
  await open(page, measuring);
  await expect(row(page, OLD).locator(".spinner")).toBeVisible();
  await expect(row(page, OLD)).toContainText("120k files, 1.4 GB");
  await expect(row(page, NEW)).toContainText("queued");
  await expect(
    page.getByRole("button", { name: "Measure", exact: true }),
  ).toHaveCount(0);
  const status = page.getByRole("status", { name: "Progress" });
  await expect(status).toHaveText("measuring 1 of 2 · 42s");
  await push(page, measured);
  await expect(row(page, OLD)).toContainText("730 MB - 1.2 GB");
  await expect(status).toHaveCount(0);
});

for (const width of [1440, 900])
  test(`nothing moves while a snapshot is measured, ${width} wide`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 700 });
    await open(page);
    const places = async () =>
      Promise.all(
        [".stats.steady", ".headbar", `.row[data-name="${NEW}"]`].map(
          async (s) => (await page.locator(s).boundingBox())!.y,
        ),
      );
    const before = await places();
    await push(page, measuring);
    await expect(page.getByRole("status", { name: "Progress" })).toBeVisible();
    expect(await places()).toEqual(before);
    await push(page, measured);
    expect(await places()).toEqual(before);
    // The running words do not cover the totals.
    await push(page, measuring);
    const status = page.getByRole("status", { name: "Progress" });
    await expect(status).toBeVisible();
    const totals = (await page
      .locator(".stats.steady > span")
      .last()
      .boundingBox())!;
    expect((await status.boundingBox())!.x).toBeGreaterThanOrEqual(
      totals.x + totals.width,
    );
  });

for (const [words, failed] of [
  [
    "No local snapshots. macOS makes them hourly while Time Machine is on.",
    false,
  ],
  ["tmutil could not list the snapshots: operation not permitted", true],
] as const)
  test(`no list: ${failed ? "an error" : "empty"}`, async ({ page }) => {
    await open(
      page,
      tmSnap({
        headline: failed ? "" : "no Time Machine snapshot",
        also: null,
        rows: [],
        count: 0,
        empty: words,
        failed,
      }),
    );
    await expect(page.locator(".whole")).toHaveText(words);
    await expect(page.locator(".whole.bad")).toHaveCount(failed ? 1 : 0);
    await expect(page.locator(".snaps .band")).toHaveCount(0);
    await expect(
      page.getByRole("button", { name: "Measure all" }),
    ).toBeDisabled();
  });

const snapshotsTray = (patch = {}) =>
  tray({
    marked: 2,
    frees: 0,
    snapshots: 2,
    snapshot_gain: "≥ 2.1 GB",
    snapshot_note: "2 snapshots marked · measured 2.1 GB - 2.5 GB added up",
    ...patch,
  });

test("a tray of snapshots says a floor, not free space", async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 700 });
  await open(page, tmSnap({}, { tray: snapshotsTray() }));
  const region = page.getByRole("region", { name: "Selection" });
  await expect(region.locator(".gain")).toHaveText("≥ 2.1 GB");
  await expect(region.locator(".from")).toHaveText(
    "at least, by deleting the marked snapshots",
  );
  await expect(region.locator(".from")).toBeVisible();
  await expect(region.locator(".what")).toHaveText(
    "2 snapshots marked · measured 2.1 GB - 2.5 GB added up",
  );
  await expect(region.locator(".what")).toBeVisible();
  await expect(region).not.toContainText("free becomes");
  await expect(region).not.toContainText("+0");
  const gauge = page.getByLabel("Free space");
  await expect(gauge).toContainText("Snapshots marked");
  await expect(gauge).not.toContainText("+0");
});

test("unmeasured snapshots are said in words", async ({ page }) => {
  await open(
    page,
    tmSnap({}, { tray: snapshotsTray({ snapshot_gain: "not measured" }) }),
  );
  const region = page.getByRole("region", { name: "Selection" });
  await expect(region.locator(".gain.words")).toHaveText("not measured");
});

test("with folders marked the Mac's figure leads", async ({ page }) => {
  await open(
    page,
    tmSnap({}, { tray: snapshotsTray({ marked: 4, frees: 3.1e9 }) }),
  );
  const region = page.getByRole("region", { name: "Selection" });
  await expect(region.locator(".gain")).toHaveText("+3.1 GB");
  await expect(region.locator(".from")).toContainText("free becomes");
  await expect(region.locator(".what")).toHaveText(
    "2 items marked · 2 snapshots marked · measured 2.1 GB - 2.5 GB added up",
  );
});

test("with docker marked too, docker's figure leads", async ({ page }) => {
  await open(
    page,
    tmSnap(
      {},
      {
        tray: snapshotsTray({ marked: 3, docker: 1, docker_frees: 1.5e9 }),
      },
    ),
  );
  const region = page.getByRole("region", { name: "Selection" });
  await expect(region.locator(".from")).toHaveText("freed inside Docker");
  await expect(region.locator(".what")).toHaveText(
    "1 Docker item marked · 2 snapshots marked · measured 2.1 GB - 2.5 GB added up",
  );
});

test("the sidebar leads to Time Machine", async ({ page }) => {
  await open(page, snap());
  await page
    .getByRole("navigation", { name: "Pages" })
    .getByRole("button", { name: "Time Machine" })
    .click();
  expect(await sent(page)).toEqual([{ type: "show", page: "time_machine" }]);
});
