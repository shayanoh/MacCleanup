import type { Page } from "@playwright/test";
import type {
  BrowseView,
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

const entry = (
  id: string,
  name: string,
  patch: Partial<BrowseView["entries"][number]> = {},
) => ({
  id,
  name,
  hits: [],
  is_dir: true,
  size: 3_000_000,
  mtime: 1_700_000_000,
  share: 0.6,
  ...patch,
});

const browse = (patch: Partial<BrowseView> = {}): BrowseView => ({
  label: "volume pgdata",
  crumbs: [{ id: "top", name: "volume pgdata" }],
  loading: false,
  error: null,
  entries: [
    entry("e1", "base"),
    entry("e2", "PG_VERSION", { is_dir: false, size: 3, share: 0.1 }),
  ],
  more: 0,
  total: 3_000_003,
  items: 2,
  sort: "size",
  reversed: false,
  filter: "",
  empty: null,
  ...patch,
});

const inside = (patch: Partial<BrowseView> = {}) =>
  snap({ screen: "docker", docker: null, browse: browse(patch) });
const deeper = () =>
  inside({
    crumbs: [
      { id: "top", name: "volume pgdata" },
      { id: "b", name: "base" },
    ],
    entries: [entry("e3", "16384")],
  });
const entryRow = (page: Page, name: string) =>
  page.locator(`.browse .row[data-name="${name}"]`);

test("the browser lists a folder, read-only", async ({ page }) => {
  await open(page, inside());
  await expect(page.locator(".main")).toContainText(
    "Read-only: nothing here can be changed.",
  );
  await expect(page.locator(".stats")).toContainText("2 items");
  await expect(page.locator(".stats")).toContainText(
    "folders counted with everything inside",
  );
  await expect(entryRow(page, "PG_VERSION")).toContainText("3 B");
  await expect(page.getByRole("checkbox")).toHaveCount(0);
  await expect(page.getByRole("region", { name: "Selection" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Up" })).toBeDisabled();
  const nav = page.getByRole("navigation", { name: "Pages" });
  await expect(nav.getByRole("button", { name: "Docker" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  await page.locator('.tile[data-name="base"]').hover();
  await expect(page.locator(".tip")).toContainText("3.0 MB");
  await expect(page.locator(".tip")).not.toContainText("frees");
});

test("folders open by name, double click and Enter; ways out", async ({
  page,
}) => {
  await open(page, inside());
  await page.getByRole("button", { name: "base", exact: true }).click();
  await page.waitForTimeout(600);
  await entryRow(page, "base").locator(".num").first().dblclick();
  await entryRow(page, "base").focus();
  await page.keyboard.press("Enter");
  await entryRow(page, "PG_VERSION").dblclick();
  await push(page, deeper());
  await page.getByRole("button", { name: "Up", exact: true }).click();
  await page.getByRole("button", { name: "volume pgdata" }).click();
  await page.getByRole("button", { name: "← Back to Docker" }).click();
  await page.getByRole("columnheader", { name: "Modified" }).click();
  await page.getByRole("button", { name: "Rescan" }).click();
  await page.getByLabel("Filter").fill("16");
  const to = (id: string) => ({ type: "browse_to", id });
  await expect
    .poll(() => sent(page))
    .toEqual([
      to("e1"),
      to("e1"),
      to("e1"),
      to("top"),
      to("top"),
      { type: "browse_back" },
      { type: "set_sort", by: "modified" },
      { type: "rescan", all: false },
      { type: "set_filter", text: "16" },
    ]);
});

test("another folder moves in and empties the filter", async ({ page }) => {
  await open(page, inside());
  await page.getByLabel("Filter").fill("ba");
  await push(page, deeper());
  await expect(page.locator(".ghost").first()).toBeAttached();
  await expect(page.getByLabel("Filter")).toHaveValue("");
  await expect(entryRow(page, "16384")).toBeVisible();
  await expect(page.locator(".ghost")).toHaveCount(0);
});

test("reading, errors and empty folders are said", async ({ page }) => {
  await open(
    page,
    inside({ loading: true, entries: [], empty: "(reading the folder…)" }),
  );
  await expect(page.getByRole("status", { name: "Progress" })).toContainText(
    "reading the folder",
  );
  await push(
    page,
    inside({ error: "this image has no shell", entries: [], empty: null }),
  );
  await expect(page.locator(".warnbar")).toContainText("no shell");
  await push(page, inside({ entries: [], empty: "(empty)", more: 2 }));
  await expect(page.locator(".main")).toContainText("(empty)");
  await expect(page.locator(".main")).toContainText("2 more not shown");
});

test("coming back keeps the tab's selection", async ({ page }) => {
  await open(page);
  await row(page, "postgres:16").locator(".num").first().click();
  await expect(row(page, "postgres:16")).toHaveClass(/sel/);
  await push(page, inside());
  await push(page, dockerSnap({ filter: "post" }));
  await expect(row(page, "postgres:16")).toHaveClass(/sel/);
  await expect(page.getByLabel("Filter")).toHaveValue("post");
});

test("the rest of a double click that opened the browser opens nothing", async ({
  page,
}) => {
  await open(page, inside());
  await entryRow(page, "base").dispatchEvent("dblclick");
  await page.getByRole("button", { name: "base", exact: true }).waitFor();
  expect(await sent(page)).toEqual([]);
});

test("a double click on Up or a crumb goes up once", async ({ page }) => {
  const crumbs = [
    { id: "top", name: "volume pgdata" },
    { id: "b", name: "base" },
    { id: "c", name: "16384" },
  ];
  await open(page, inside({ crumbs }));
  await page.getByRole("button", { name: "Up", exact: true }).dblclick();
  expect(await sent(page)).toEqual([{ type: "browse_to", id: "b" }]);
  await page.getByRole("button", { name: "volume pgdata" }).dblclick();
  expect(await sent(page)).toEqual([
    { type: "browse_to", id: "b" },
    { type: "browse_to", id: "top" },
  ]);
});

test("a filter still waiting is sent before looking inside, not into it", async ({
  page,
}) => {
  await open(page);
  await page.getByLabel("Filter").fill("web");
  await page
    .getByRole("button", { name: "web:latest", exact: true })
    .dispatchEvent("click");
  await push(page, inside());
  await page.waitForTimeout(300);
  expect(await sent(page)).toEqual([
    { type: "set_filter", text: "web" },
    { type: "look_inside", id: "i1" },
  ]);
});

test("a filter still waiting in the browser stays there", async ({ page }) => {
  await open(page, inside());
  await page.getByLabel("Filter").fill("ba");
  await push(page, dockerSnap());
  await page.waitForTimeout(300);
  expect(await sent(page)).toEqual([]);
});

test("the browser's table header goes up, once a click", async ({ page }) => {
  await open(page, inside());
  const upper = page.getByRole("button", { name: "Go up a folder" });
  await expect(upper).toHaveCount(0);
  await push(page, deeper());
  await upper.dblclick();
  expect(await sent(page)).toEqual([{ type: "browse_to", id: "top" }]);
});

const top = async (page: Page, selector: string) =>
  (await page.locator(selector).first().boundingBox())?.y;
const progress = (page: Page) => page.getByRole("status", { name: "Progress" });

for (const width of [1440, 900]) {
  test(`nothing moves while a folder is read, ${width} wide`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 800 });
    await open(page, inside());
    const before = [await top(page, ".stage"), await top(page, ".row.head")];
    await push(page, inside({ loading: true }));
    // A quick listing shows nothing at all.
    await expect(progress(page)).toHaveCount(0);
    await expect(progress(page)).toContainText("reading the folder");
    await expect(page.locator(".stats").getByRole("status")).toBeVisible();
    expect([await top(page, ".stage"), await top(page, ".row.head")]).toEqual(
      before,
    );
    await push(page, inside());
    await expect(progress(page)).toHaveCount(0);
  });

  test(`nothing moves while Docker is read, ${width} wide`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 800 });
    await open(page);
    const before = [await top(page, ".vmstrip"), await top(page, ".headbar")];
    const status = {
      ...page_().status,
      reading: { phase: "reading image layers", done: 12, total: 400 },
    };
    await push(page, dockerSnap({ status }));
    await expect(progress(page)).toContainText("reading image layers 12/400");
    await expect(progress(page)).toBeInViewport({ ratio: 1 });
    expect([await top(page, ".vmstrip"), await top(page, ".headbar")]).toEqual(
      before,
    );
  });
}

test("the first read of Docker has its line ready", async ({ page }) => {
  const status = { reading: null, error: null, warning: null, totals: null };
  const bare = { strip: null, band: null, lines: [], graph: [] };
  await open(page, dockerSnap({ status, ...bare }));
  const before = await top(page, ".headbar");
  const reading = { phase: "connecting to Docker", done: 0, total: 0 };
  await push(page, dockerSnap({ status: { ...status, reading }, ...bare }));
  await expect(progress(page)).toContainText("connecting to Docker");
  expect(await top(page, ".headbar")).toEqual(before);
});

test("narrow with details open: the progress takes the totals' place", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 700 });
  await open(page, dockerSnap({ detail: detail() }));
  const words = page.locator(".stats").getByText("in use inside Docker");
  await expect(words).toBeInViewport({ ratio: 1 });
  // The details panel slides in; measure once the page has its final width.
  await page.evaluate(() =>
    Promise.all(
      document
        .getAnimations()
        .filter((a) => a instanceof CSSTransition)
        .map((a) => a.finished),
    ),
  );
  const before = await top(page, ".headbar");
  const reading = { phase: "reading image layers", done: 12, total: 400 };
  await push(
    page,
    dockerSnap({ detail: detail(), status: { ...page_().status, reading } }),
  );
  await expect(progress(page)).toBeInViewport({ ratio: 1 });
  // Never half covered: the old figures step aside while it reads.
  await expect(words).toBeHidden();
  expect(await top(page, ".headbar")).toEqual(before);
  await push(page, dockerSnap({ detail: detail() }));
  await expect(words).toBeVisible();
});

test("the browser's totals and its progress sit side by side", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 700 });
  await open(page, inside({ items: 5000, total: 888_000_000_000 }));
  await push(
    page,
    inside({ loading: true, items: 5000, total: 888_000_000_000 }),
  );
  const box = await progress(page).boundingBox();
  const words = await page
    .locator(".stats")
    .getByText("folders counted with everything inside")
    .boundingBox();
  expect(words!.x + words!.width).toBeLessThanOrEqual(box!.x);
});

test("the browser's graph and column headers stay while its list scrolls", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1240, height: 700 });
  const entries = Array.from({ length: 40 }, (_, i) =>
    entry(`e${i}`, `item-${i}`),
  );
  await open(page, inside({ entries, items: 40 }));
  const places = async () => [
    await top(page, ".pinned .map"),
    await top(page, ".headbar"),
  ];
  const before = await places();
  await entryRow(page, "item-39").scrollIntoViewIfNeeded();
  await expect(entryRow(page, "item-39")).toBeInViewport();
  expect(await places()).toEqual(before);
});
