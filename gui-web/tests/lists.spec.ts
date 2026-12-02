import {
  expect,
  groupLine,
  listSnap,
  push,
  rowLine,
  sent,
  snap,
  test,
} from "./app";
import type { Page } from "@playwright/test";
import type { DetailView } from "../src/types";

const row = (page: Page, name: string) =>
  page.locator(`.row.item[data-name="${name}"]`);
const group = (page: Page, title: string) =>
  page.locator(`.row.ghead[data-name="${title}"]`);

async function open(page: Page, s = listSnap()) {
  await page.goto("/");
  await push(page, s);
}

test("Caches & Projects can be opened from the sidebar", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Caches & Projects" }).click();
  expect(await sent(page)).toEqual([{ type: "show", page: "caches" }]);
});

test("a row, a group and a section box each ask to toggle their line", async ({
  page,
}) => {
  await open(page);
  await page.getByLabel("Mark node_modules").click();
  await page.getByLabel("Mark ~/dev/web").click();
  await page.getByLabel("Mark PROJECTS").click();
  expect(await sent(page)).toEqual([
    { type: "toggle_mark", page: "caches", id: "r1" },
    { type: "toggle_mark", page: "caches", id: "g1" },
    { type: "toggle_mark", page: "caches", id: "s1" },
  ]);
  await expect(page.getByLabel("Mark node_modules")).not.toBeChecked();
});

test("a locked row cannot be ticked and says why", async ({ page }) => {
  await open(
    page,
    listSnap({
      lines: [
        groupLine("g1", "Safari", { apple: true }),
        rowLine("r1", "Safari.app", { locked: "apple" }),
        rowLine("r2", "cache", { locked: "running" }),
      ],
    }),
  );
  await expect(page.getByLabel("Mark Safari.app")).toBeDisabled();
  await expect(row(page, "Safari.app")).toContainText("Apple's");
  await expect(row(page, "cache")).toContainText("running");
});

test("folding says the state wanted", async ({ page }) => {
  await open(page);
  await page.getByRole("button", { name: "Fold ~/dev/web" }).click();
  await page.getByRole("button", { name: "Unfold ~/dev/old" }).click();
  await page.getByRole("button", { name: "Fold all", exact: true }).click();
  await page.getByRole("button", { name: "Unfold all" }).click();
  expect(await sent(page)).toEqual([
    { type: "set_fold", id: "g1", open: false },
    { type: "set_fold", id: "g2", open: true },
    { type: "fold_all", open: false },
    { type: "fold_all", open: true },
  ]);
});

test("the filter is sent once after a pause and its hits are marked", async ({
  page,
}) => {
  await open(page);
  await page.getByLabel("Filter").pressSequentially("web", { delay: 20 });
  await expect
    .poll(() => sent(page))
    .toEqual([{ type: "set_filter", text: "web" }]);
  await push(
    page,
    listSnap({
      filter: "web",
      shown: 1,
      lines: [
        // The emoji is one letter to Rust and two code units here.
        groupLine("g1", "🦀/web", { hits: [2, 3, 4] }),
        rowLine("r1", "node_modules", { hits: [0] }),
      ],
    }),
  );
  await expect(group(page, "🦀/web").locator("mark")).toHaveText("web");
  await expect(row(page, "node_modules").locator("mark")).toHaveText("n");
  await expect(page.getByText("1 shown of 4")).toBeVisible();
  // Cutting the name for the highlight must not put spaces into it.
  const name = row(page, "node_modules").locator(".line .t");
  expect(await name.evaluate((el) => el.textContent?.trim())).toBe(
    "node_modules",
  );
});

test("a header sorts and shows which way", async ({ page }) => {
  await open(page);
  const disk = page.getByRole("columnheader", { name: "On disk" });
  await expect(disk).toHaveAttribute("aria-sort", "descending");
  await disk.click();
  await page.getByRole("columnheader", { name: "Name" }).click();
  expect(await sent(page)).toEqual([
    { type: "set_sort", by: "disk" },
    { type: "set_sort", by: "name" },
  ]);
});

test("rows say what they free, how they are cleaned and what is kept", async ({
  page,
}) => {
  await open(page);
  await expect(row(page, "pnpm store")).toContainText("≤1.0 KB");
  await expect(row(page, "pnpm store")).toContainText("Runs");
  await expect(row(page, "pnpm store")).toContainText("pnpm store prune");
  await expect(row(page, "node_modules")).toContainText(
    "comes back on the next install",
  );
  await expect(row(page, "dist")).toContainText("queued");
  await expect(row(page, "dist")).toContainText("kept");
  await expect(row(page, "node_modules")).toContainText("2.5 KB");
});

test("the totals, the empty reason and the lines not shown", async ({
  page,
}) => {
  await open(page);
  const totals = page.locator(".stats");
  await expect(totals).toContainText("4 items");
  await expect(totals).toContainText("8.0 KB");
  await expect(totals).toContainText("12.0 KB");
  await expect(page.getByText(/shown of/)).toHaveCount(0);
  await push(page, listSnap({ more: 12 }));
  await expect(page.getByText("12 more not shown")).toBeVisible();
  await push(page, listSnap({ lines: [], empty: "(nothing found)" }));
  await expect(page.getByText("(nothing found)")).toBeVisible();
});

test("the status says what is being read and what is missing", async ({
  page,
}) => {
  await open(
    page,
    listSnap(
      {},
      {
        status: {
          ...snap().status,
          scanning: true,
          files: 1234,
          tools: { phase: "asking pnpm", done: 2, total: 5 },
          fda_missing: true,
          root_note: "scan root is /x: only what is under it is listed",
        },
      },
    ),
  );
  const status = page.getByRole("status", { name: "Progress" });
  await expect(status).toContainText("1234 files");
  await expect(status).toContainText("asking pnpm 2/5");
  await expect(page.getByText("Full Disk Access is missing")).toBeVisible();
  await expect(page.getByText("scan root is /x")).toBeVisible();
  await page.getByRole("button", { name: "Rescan", exact: true }).click();
  expect(await sent(page)).toEqual([{ type: "rescan", all: true }]);
});

test("a section band says what its marks free", async ({ page }) => {
  const base = listSnap();
  const lines = base.list!.lines.slice();
  lines[0] = {
    kind: "section",
    id: "s1",
    section: "apps",
    title: "INSTALLED APPS",
    disk: 12000,
    marked: 2,
    frees: 4000,
    waiting: true,
  };
  await open(page, listSnap({ lines }));
  const band = page.locator('.row.band[data-name="INSTALLED APPS"]');
  await expect(band).toContainText("2 marked");
  await expect(band).toContainText("frees 4.0 KB");
  await expect(band).toContainText("home folder still scanning");
});

test("the keyboard moves, marks, folds and shows", async ({ page }) => {
  await open(page);
  await row(page, "node_modules").focus();
  await page.keyboard.press(" ");
  await page.keyboard.press("ArrowDown");
  await expect(row(page, "pnpm store")).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowUp");
  await expect(group(page, "~/dev/web")).toBeFocused();
  await page.keyboard.press("Enter");
  await row(page, "node_modules").focus();
  await page.keyboard.press("Enter");
  expect(await sent(page)).toEqual([
    { type: "toggle_mark", page: "caches", id: "r1" },
    { type: "set_fold", id: "g1", open: false },
    { type: "show_in_explorer", id: "r1" },
  ]);
});

test("the tray adds what tool commands may free", async ({ page }) => {
  await open(
    page,
    listSnap({}, { tray: { marked: 2, frees: 1000, up_to: 5000 } }),
  );
  const tray = page.getByRole("region", { name: "Selection" });
  await expect(tray).toContainText("up to 5.0 KB by tool commands");
  await tray.getByRole("button", { name: "Review" }).click();
  expect(await sent(page)).toEqual([{ type: "open_review" }]);
});

test("there is no button that marks everything", async ({ page }) => {
  await open(page);
  await expect(page.getByRole("button", { name: /mark all/i })).toHaveCount(0);
});

test("markup in a list name stays text", async ({ page }) => {
  const evil = "<img src=x onerror=window.__pwned=1>";
  await open(page, listSnap({ lines: [rowLine("r1", evil, { regen: evil })] }));
  await expect(page.locator(".row.item")).toContainText(evil);
  expect(await page.evaluate(() => window.__pwned)).toBeUndefined();
});

const detail = (patch: Partial<DetailView> = {}): DetailView => ({
  id: "r1",
  name: "node_modules",
  path: "/Users/demo/dev/web/node_modules",
  safety: "safe",
  regen: "the next install",
  note: "linked from two apps",
  command: null,
  program: null,
  mark: "unmarked",
  locked: null,
  space: {
    kind: "measured",
    frees_now: 1000,
    snapshots: 2000,
    shared_outside: 3000,
    shared_inside: 4000,
    saved: 5000,
  },
  set_frees: 7000,
  any_marked: true,
  holders: [{ path: "~/dev/old/node_modules", disk: 9000, mark: "unmarked" }],
  can_relate: true,
  ...patch,
});

const panel = (page: Page) =>
  page.getByRole("complementary", { name: "Details" });

test("clicking a row asks for its details and clicking again drops them", async ({
  page,
}) => {
  await open(page);
  await row(page, "node_modules").click();
  await row(page, "node_modules").click();
  expect(await sent(page)).toEqual([
    { type: "inspect", id: "r1" },
    { type: "inspect", id: null },
  ]);
});

test("the inspector shows the details and acts on the row", async ({
  page,
}) => {
  await open(page, listSnap({ detail: detail() }));
  const p = panel(page);
  await expect(p).toContainText("comes back: the next install");
  await expect(p).toContainText("linked from two apps");
  await expect(p).toContainText("frees now 1.0 KB");
  await expect(p).toContainText("held by snapshots 2.0 KB");
  await expect(p).toContainText("shared with other places 3.0 KB (stays)");
  await expect(p).toContainText("with everything you marked: frees 7.0 KB");
  await expect(p).toContainText("also holds this data (1 not marked)");
  await expect(p).toContainText("~/dev/old/node_modules");
  await p.getByRole("button", { name: "Mark related" }).click();
  await p.getByRole("button", { name: "Mark for cleanup" }).click();
  await p.getByRole("button", { name: "Show in Explorer" }).click();
  expect(await sent(page)).toEqual([
    { type: "mark_related", id: "r1" },
    { type: "toggle_mark", page: "caches", id: "r1" },
    { type: "show_in_explorer", id: "r1" },
  ]);
});

test("a command row's details say what runs it; no related button elsewhere", async ({
  page,
}) => {
  await open(
    page,
    listSnap({
      detail: detail({
        command: "pnpm store prune",
        program: "/opt/pnpm",
        space: { kind: "outside", disk: 6000 },
        can_relate: false,
        locked: "it is running",
      }),
    }),
  );
  const p = panel(page);
  await expect(p).toContainText("cleaned with: pnpm store prune");
  await expect(p).toContainText("via /opt/pnpm");
  await expect(p).toContainText("outside the scan");
  await expect(p).toContainText("it is running");
  await expect(p.getByRole("button", { name: "Mark related" })).toHaveCount(0);
  await expect(
    p.getByRole("button", { name: "Mark for cleanup" }),
  ).toBeDisabled();
});

test("a selected header says what marking it does", async ({ page }) => {
  await open(page);
  await page.locator('.row.band[data-name="PROJECTS"] .said').click();
  await expect(panel(page)).toContainText(
    "Marking this marks every folder in this section",
  );
  await group(page, "~/dev/web").click();
  await expect(panel(page)).toContainText(
    "Marking this marks every folder here",
  );
});

const tiles = [
  {
    id: "g1",
    label: "web",
    size: 4000,
    disk: 6000,
    frees: 5000,
    weight: 6000,
    safety: "safe" as const,
    marked: false,
    selected: false,
  },
  {
    id: "g2",
    label: "old",
    size: 2000,
    disk: 3000,
    frees: null,
    weight: 3000,
    safety: "caution" as const,
    marked: true,
    selected: false,
  },
];

test("the graph shows the groups and is linked to their headers", async ({
  page,
}) => {
  await open(page, listSnap({ graph: tiles }));
  const tile = page.locator('.tile[data-name="web"]');
  await expect(page.locator('.tile[data-name="old"]')).toHaveClass(/marked/);
  await group(page, "~/dev/web").hover();
  await expect(tile).toHaveClass(/hov/);
  await tile.click();
  await expect(group(page, "~/dev/web")).toHaveClass(/sel/);
  expect(await sent(page)).toEqual([{ type: "inspect", id: "g1" }]);
  await page.getByRole("button", { name: "Bars" }).click();
  await expect(page.locator('.bar-row[data-name="web"]')).toHaveClass(/sel/);
});

test("the Explorer selects the row asked for, once", async ({ page }) => {
  await page.goto("/");
  const base = snap().explorer;
  const asked = snap({
    explorer: { ...base, focus: { key: "notes.txt", seq: 1 } },
  });
  await push(page, asked);
  const notes = page.locator('.row[data-name="notes.txt"]');
  await expect(notes).toHaveClass(/sel/);
  await page.getByRole("button", { name: "Details of .cargo" }).click();
  await push(page, { ...asked, seq: 3 });
  await expect(page.locator('.row[data-name=".cargo"]')).toHaveClass(/sel/);
  await expect(notes).not.toHaveClass(/sel/);
});

test("coming from a list, the Explorer opens with the row selected", async ({
  page,
}) => {
  await open(page);
  const base = snap().explorer;
  await push(
    page,
    snap({
      explorer: {
        ...base,
        path: "/Users/demo/dev",
        can_go_up: true,
        focus: { key: "notes.txt", seq: 1 },
      },
    }),
  );
  await expect(page.locator('.row[data-name="notes.txt"]')).toHaveClass(/sel/);
});
