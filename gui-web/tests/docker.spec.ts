import type { Page } from "@playwright/test";
import type {
  DockerDetailView,
  DockerLineView,
  DockerPageView,
} from "../src/types";
import { expect, push, sent, snap, test, tray } from "./app";

const line = (
  id: string,
  name: string,
  patch: Partial<DockerLineView> = {},
): DockerLineView => ({
  id,
  depth: 1,
  kind: "image",
  name,
  hits: [],
  tags: [],
  safety: "safe",
  open: null,
  markable: true,
  marked: false,
  refused: false,
  size: 500_000_000,
  frees: { kind: "exact", bytes: 400_000_000 },
  last_used: "3 d ago",
  proxy: false,
  created: "2 mo ago",
  share: 0.5,
  can_look: true,
  ...patch,
});

const page_ = (patch: Partial<DockerPageView> = {}): DockerPageView => ({
  status: {
    reading: null,
    error: null,
    warning: null,
    totals: { images: 4, volumes: 5, cache: 6, in_use: 21_200_000_000 },
  },
  strip: {
    id: "trim",
    text: "Docker.raw takes 63.9 GB on this Mac, 21.2 GB in use inside",
    up_to: 42_700_000_000,
    marked: true,
    auto: true,
  },
  tabs: [
    { key: "images", title: "Images", items: 4, size: 18e9, marked: 1 },
    { key: "volumes", title: "Volumes", items: 5, size: 2e9, marked: 0 },
    { key: "cache", title: "Build cache", items: 6, size: 4e9, marked: 0 },
  ],
  tab: "images",
  band: {
    id: "band",
    title: "IMAGES",
    count: 4,
    size: 18e9,
    marked: 1,
    frees: 400_000_000,
  },
  lines: [
    line("i1", "web:latest", { open: true, tags: ["running"] }),
    line("l1", "RUN apt-get update", {
      depth: 2,
      kind: "layer",
      markable: false,
      can_look: false,
      share: null,
      frees: { kind: "shared" },
    }),
    line("c1", "old", {
      depth: 2,
      kind: "container",
      can_look: false,
      share: null,
      size: null,
      frees: { kind: "none" },
      proxy: true,
    }),
    line("i2", "postgres:16", {
      open: false,
      marked: true,
      frees: { kind: "at_most", bytes: 300_000_000 },
    }),
    line("i3", "busy:1", { refused: true, markable: false, safety: "guard" }),
  ],
  more: 0,
  empty: null,
  sort: "size",
  reversed: false,
  filter: "",
  graph: [
    {
      id: "i1",
      label: "web:latest",
      weight: 10,
      size: 10,
      disk: 10,
      frees: 5,
      safety: "safe",
      marked: false,
      selected: false,
    },
  ],
  detail: null,
  ...patch,
});

const detail = (patch: Partial<DockerDetailView> = {}): DockerDetailView => ({
  id: "i1",
  title: "web:latest",
  safety: "safe",
  lines: [
    { tone: "id", text: "image:sha256:aaa" },
    { tone: "warn", text: "remove these containers first: old" },
    { tone: "text", text: "<img src=x onerror=window.__pwned=1>" },
  ],
  markable: true,
  marked: false,
  refused: false,
  can_look: true,
  needed: false,
  ...patch,
});

const dockerSnap = (patch: Partial<DockerPageView> = {}) =>
  snap({ screen: "docker", docker: page_(patch) });

async function open(page: Page, s = dockerSnap()) {
  await page.goto("/");
  await push(page, s);
}

const row = (page: Page, name: string) =>
  page.locator(`.row.item[data-name="${name}"]`);
const toggle = (id: string) => ({ type: "toggle_mark", page: "docker", id });

test("Docker can be opened from the sidebar", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Docker" }).click();
  expect(await sent(page)).toEqual([{ type: "show", page: "docker" }]);
});

test("each tab shows its figures and can be picked", async ({ page }) => {
  await open(page);
  const tabs = page.getByRole("tablist");
  await expect(tabs.getByRole("tab", { name: /Images/ })).toContainText(
    "4 items · 18.0 GB",
  );
  await expect(tabs.getByRole("tab", { name: /Images/ })).toContainText(
    "1 marked",
  );
  await tabs.getByRole("tab", { name: /Volumes/ }).click();
  await tabs.getByRole("tab", { name: /Build cache/ }).click();
  expect(await sent(page)).toEqual([
    { type: "set_tab", tab: "volumes" },
    { type: "set_tab", tab: "cache" },
  ]);
});

test("lines say what Docker says about them", async ({ page }) => {
  await open(page);
  await expect(row(page, "web:latest")).toContainText("running");
  await expect(row(page, "RUN apt-get update")).toContainText("shared");
  await expect(page.getByLabel("Mark RUN apt-get update")).toHaveCount(0);
  await expect(row(page, "old")).toContainText("~3 d ago");
  await expect(row(page, "postgres:16")).toContainText("≤300 MB");
  await expect(page.getByLabel("Mark postgres:16")).toBeChecked();
  await expect(row(page, "busy:1")).toHaveClass(/dim/);
  await expect(page.locator(".stats")).toContainText("5 volumes");
  await expect(page.locator(".stats")).toContainText("21.2 GB");
});

test("a row, the band and the VM disk strip ask to be marked", async ({
  page,
}) => {
  await open(page);
  const strip = page.locator(".vmstrip");
  await expect(strip).toContainText("≤ 42.7 GB");
  await expect(strip).toContainText("Marked with your removals");
  await page.getByLabel("Mark web:latest").click();
  await page.getByLabel("Mark busy:1").click();
  await page.getByLabel("Mark IMAGES").click();
  await page.getByLabel("Mark Shrink VM disk").click();
  expect(await sent(page)).toEqual([
    toggle("i1"),
    toggle("i3"),
    toggle("band"),
    toggle("trim"),
  ]);
});

test("the strip and the info button show details", async ({ page }) => {
  await open(page);
  await page.locator(".vmstrip .why").click();
  await page.getByRole("button", { name: "Details of web:latest" }).click();
  expect(await sent(page)).toEqual([
    { type: "inspect", id: "trim" },
    { type: "inspect", id: "i1" },
  ]);
});

test("the inspector marks, looks inside and takes the containers along", async ({
  page,
}) => {
  await open(page, dockerSnap({ detail: detail() }));
  const aside = page.getByRole("complementary", { name: "Details" });
  await expect(aside).toContainText("<img src=x");
  await expect(aside.locator("img")).toHaveCount(0);
  await aside.getByRole("button", { name: "Mark for cleanup" }).click();
  await aside
    .getByRole("button", { name: "Mark the containers it needs" })
    .click();
  await aside.getByRole("button", { name: "Look inside" }).click();
  await push(page, dockerSnap({ detail: detail({ needed: true }) }));
  await aside.getByRole("button", { name: "Unmark them" }).click();
  expect(await sent(page)).toEqual([
    toggle("i1"),
    { type: "mark_needed", id: "i1", marked: true },
    { type: "look_inside", id: "i1" },
    { type: "mark_needed", id: "i1", marked: false },
  ]);
});

test("a refused item offers no mark button", async ({ page }) => {
  await open(
    page,
    dockerSnap({
      detail: detail({ refused: true, markable: false, needed: null }),
    }),
  );
  const aside = page.getByRole("complementary", { name: "Details" });
  await expect(aside.getByRole("button", { name: /ark/ })).toHaveCount(0);
});

test("the name and its chevron look inside at once", async ({ page }) => {
  await open(page);
  await page.getByRole("button", { name: "web:latest", exact: true }).click();
  expect(await sent(page)).toEqual([{ type: "look_inside", id: "i1" }]);
});

test("a double click on the row looks inside; one click shows details", async ({
  page,
}) => {
  await open(page);
  await row(page, "web:latest").locator(".num").first().dblclick();
  await page.waitForTimeout(700);
  expect(await sent(page)).toEqual([{ type: "look_inside", id: "i1" }]);
  await row(page, "postgres:16").locator(".num").first().click();
  await expect
    .poll(() => sent(page))
    .toContainEqual({ type: "inspect", id: "i2" });
  // A container has nothing inside to look at: no wait.
  await expect(
    row(page, "old").getByRole("button", { name: "old", exact: true }),
  ).toHaveCount(0);
});

test("folds, filter, sort, rescan and the graph", async ({ page }) => {
  await open(page);
  await page.getByRole("button", { name: "Fold web:latest" }).click();
  await page.getByRole("button", { name: "Unfold postgres:16" }).click();
  await page.getByRole("button", { name: "Fold all", exact: true }).click();
  await page.getByRole("button", { name: "Unfold all", exact: true }).click();
  await page.getByRole("columnheader", { name: "Last used" }).click();
  await page.getByRole("columnheader", { name: "Created" }).click();
  await page.getByRole("button", { name: "Rescan" }).click();
  await page.locator('.tile[data-name="web:latest"]').click();
  await page.getByLabel("Filter").fill("web");
  await expect
    .poll(() => sent(page))
    .toEqual([
      { type: "set_fold", id: "i1", open: false },
      { type: "set_fold", id: "i2", open: true },
      { type: "fold_all", open: false },
      { type: "fold_all", open: true },
      { type: "set_sort", by: "last_used" },
      { type: "set_sort", by: "created" },
      { type: "rescan", all: true },
      { type: "inspect", id: "i1" },
      { type: "set_filter", text: "web" },
    ]);
  await expect(
    page.getByRole("columnheader", { name: "Size" }),
  ).toHaveAttribute("aria-sort", "descending");
});

test("keys mark, look inside, fold and unfold", async ({ page }) => {
  await open(page);
  await row(page, "web:latest").focus();
  await page.keyboard.press(" ");
  await page.keyboard.press("Enter");
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("ArrowDown");
  await expect(row(page, "RUN apt-get update")).toBeFocused();
  await row(page, "postgres:16").focus();
  await page.keyboard.press("ArrowRight");
  expect(await sent(page)).toEqual([
    toggle("i1"),
    { type: "look_inside", id: "i1" },
    { type: "set_fold", id: "i1", open: false },
    { type: "set_fold", id: "i2", open: true },
  ]);
});

test("reading, errors, warnings and an empty tab are said", async ({
  page,
}) => {
  const status = { reading: null, error: null, warning: null, totals: null };
  await open(
    page,
    dockerSnap({
      status: {
        ...status,
        reading: { phase: "reading Docker", done: 0, total: 0 },
      },
      strip: null,
      band: null,
      lines: [],
      graph: [],
      empty: null,
    }),
  );
  await expect(page.getByRole("status", { name: "Progress" })).toContainText(
    "reading Docker",
  );
  await push(
    page,
    dockerSnap({
      status: {
        ...status,
        error: "Docker Desktop is not running",
        warning: "Docker still lists 1 item",
      },
      strip: null,
      band: null,
      lines: [],
      graph: [],
      empty: "(nothing here)",
      more: 3,
    }),
  );
  await expect(page.locator(".main")).toContainText(
    "Docker Desktop is not running",
  );
  await expect(page.locator(".main")).toContainText(
    "Docker still lists 1 item",
  );
  await expect(page.locator(".main")).toContainText("(nothing here)");
  await expect(page.locator(".main")).toContainText("3 more not shown");
  await expect(page.locator(".vmstrip")).toHaveCount(0);
});

test("the tray sits under the page", async ({ page }) => {
  const s = dockerSnap();
  s.tray = tray({ marked: 1, docker: 1, docker_frees: 5, frees: 0 });
  await open(page, s);
  await expect(page.getByRole("region", { name: "Selection" })).toContainText(
    "freed inside Docker",
  );
});
