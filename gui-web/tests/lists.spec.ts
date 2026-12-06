import {
  expect,
  groupLine,
  listSnap,
  push,
  rowLine,
  sent,
  snap,
  test,
  tray,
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
        rowLine("r1", "Safari.app", { locked: "Apple's" }),
        rowLine("r2", "cache", { locked: "running" }),
        rowLine("r3", "busy-logs", { locked: "in use by Claude", kept: true }),
      ],
    }),
  );
  await expect(page.getByLabel("Mark Safari.app")).toBeDisabled();
  await expect(row(page, "Safari.app")).toContainText("Apple's");
  await expect(row(page, "cache")).toContainText("running");
  // A temporary folder says which program holds it, so it can be quit.
  await expect(page.getByLabel("Mark busy-logs")).toBeDisabled();
  await expect(row(page, "busy-logs")).toContainText("in use by Claude");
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
    listSnap({}, { tray: tray({ marked: 2, frees: 1000, up_to: 5000 }) }),
  );
  const region = page.getByRole("region", { name: "Selection" });
  await expect(region).toContainText("up to 5.0 KB by tool commands");
  await region.getByRole("button", { name: "Review" }).click();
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
  await row(page, "node_modules").locator(".why").click();
  await expect.poll(async () => (await sent(page))?.length).toBe(1);
  await row(page, "node_modules").locator(".why").click();
  await expect
    .poll(() => sent(page))
    .toEqual([
      { type: "inspect", id: "r1" },
      { type: "inspect", id: null },
    ]);
});

test("the inspector shows the details and acts on the row", async ({
  page,
}) => {
  await open(page, listSnap({ detail: detail() }));
  const p = panel(page);
  await expect(p).toContainText("the next install");
  await expect(p).toContainText("linked from two apps");
  await expect(p).toContainText("Frees now");
  await expect(p).toContainText("Shared elsewhere, stays");
  await expect(p).toContainText("3.0 KB");
  await expect(p).toContainText("Everything marked frees");
  await expect(p).toContainText("1 not marked");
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
  await expect(p.locator("code")).toHaveText("pnpm store prune");
  await expect(p).toContainText("via /opt/pnpm");
  await expect(p).toContainText("Outside the scan");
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

/** The next snapshot of a page that stayed where it was. */
const again = (page: Page, s = listSnap()) => push(page, { ...s, seq: 9 });

test("a selection survives the next snapshot", async ({ page }) => {
  await open(page);
  await page.locator('.row.band[data-name="PROJECTS"] .said').click();
  await again(page);
  await expect(panel(page)).toContainText("Marking this marks every folder");
  const info = page.getByRole("button", { name: "Details of node_modules" });
  await info.click();
  await again(page, listSnap({ detail: detail() }));
  await expect(info).toHaveAttribute("aria-pressed", "true");
  await expect(row(page, "node_modules")).toHaveClass(/sel/);
});

test("a filter being typed survives the next snapshot", async ({ page }) => {
  await open(page);
  await page.getByLabel("Filter").fill("web");
  await again(page);
  await expect(page.getByLabel("Filter")).toHaveValue("web");
});

test("every cell of a row is on one line, under its header", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1100, height: 800 });
  await open(page);
  const item = row(page, "node_modules");
  const cells = item.locator(":scope > *");
  await expect(cells).toHaveCount(7);
  const head = page.locator(".row.head > *");
  const line = (await item.boundingBox())!;
  for (const n of [2, 3, 4, 5]) {
    const cell = (await cells.nth(n).boundingBox())!;
    const above = (await head.nth(n).boundingBox())!;
    expect(
      Math.abs(cell.y + cell.height / 2 - (line.y + line.height / 2)),
    ).toBeLessThan(4);
    expect(
      Math.abs(cell.x + cell.width - (above.x + above.width)),
    ).toBeLessThan(4);
  }
});

test("the fold control is a button big enough to hit", async ({ page }) => {
  await open(page);
  const box = (await page
    .getByRole("button", { name: "Fold ~/dev/web" })
    .boundingBox())!;
  expect(Math.min(box.width, box.height)).toBeGreaterThanOrEqual(28);
});

const long = () =>
  listSnap({
    graph: tiles,
    lines: [
      groupLine("g1", "~/dev/web"),
      ...Array.from({ length: 40 }, (_, i) => rowLine(`r${i}`, `folder${i}`)),
      groupLine("g2", "~/dev/old"),
    ],
  });

test("the graph and the headers stay while the list scrolls", async ({
  page,
}) => {
  await open(page, long());
  const map = page.getByRole("group", { name: "Group sizes" });
  const head = page.getByRole("columnheader", { name: "On disk" });
  const before = [await map.boundingBox(), await head.boundingBox()];
  await row(page, "folder39").scrollIntoViewIfNeeded();
  await expect(row(page, "folder39")).toBeInViewport();
  expect([await map.boundingBox(), await head.boundingBox()]).toEqual(before);
});

test("picking a box of the graph does not scroll the list", async ({
  page,
}) => {
  await open(page, long());
  await page.locator('.tile[data-name="old"]').click();
  await expect(group(page, "~/dev/old")).toHaveClass(/sel/);
  await expect(group(page, "~/dev/web")).toBeInViewport();
  expect(await page.locator(".scroll").evaluate((el) => el.scrollTop)).toBe(0);
});

test("the graph can be hidden, and stays hidden", async ({ page }) => {
  await open(page, listSnap({ graph: tiles }));
  const map = page.locator(".graph");
  await page.getByRole("button", { name: "Hide", exact: true }).click();
  await expect(map).toHaveCount(0);
  await page.reload();
  await push(page, listSnap({ graph: tiles }));
  await expect(page.locator(".row.head")).toBeVisible();
  await expect(map).toHaveCount(0);
  await page.getByRole("button", { name: "Treemap" }).click();
  await expect(map).toHaveCount(1);
});

test("the details are laid out in sections with their figures", async ({
  page,
}) => {
  await open(
    page,
    listSnap({ detail: detail({ command: "x prune", program: "/opt/x" }) }),
  );
  const p = panel(page);
  for (const title of ["Space", "Comes back", "Cleaned with", "Shared with"])
    await expect(p.getByRole("heading", { name: title })).toBeVisible();
  const figure = (label: string) =>
    p.locator(".figures div", { hasText: label }).locator("dd");
  await expect(figure("Frees now")).toHaveText("1.0 KB");
  await expect(figure("Held by snapshots")).toHaveText("2.0 KB");
  await expect(figure("Everything marked frees")).toHaveText("7.0 KB");
  // A size never breaks across two lines.
  const size = p.locator(".holders li .size").first();
  expect((await size.boundingBox())!.height).toBeLessThan(24);
});

test("the details panel is wide, can be resized and remembers it", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1300, height: 800 });
  await open(page, listSnap({ detail: detail() }));
  const width = async () => (await panel(page).boundingBox())!.width;
  await expect.poll(width).toBe(360);
  const handle = page.getByRole("separator", { name: "Resize details" });
  await handle.focus();
  await page.keyboard.press("ArrowLeft");
  await expect.poll(width).toBe(380);
  const box = (await handle.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, 300);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 - 60, 300, { steps: 4 });
  await page.mouse.up();
  await expect.poll(width).toBe(440);
  await page.reload();
  await push(page, listSnap({ detail: detail() }));
  await expect.poll(width).toBe(440);
  await handle.focus();
  for (let i = 0; i < 20; i++) await page.keyboard.press("ArrowRight");
  await expect.poll(width).toBe(300);
});

test("the window itself never scrolls and its buttons stay on one line", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1240, height: 800 });
  await open(page, listSnap({ detail: detail() }));
  await expect(panel(page)).toBeVisible();
  const over = () =>
    page.evaluate(
      () =>
        document.documentElement.scrollHeight -
        document.documentElement.clientHeight,
    );
  await expect.poll(over).toBe(0);
  // Nor can anything inside be scrolled out of its place, as focusing or
  // revealing a row would.
  await row(page, "node_modules").evaluate((el) => {
    el.scrollIntoView({ block: "start" });
    document.querySelector(".main")!.scrollTop = 100;
  });
  const rescan = page.getByRole("button", { name: "Rescan", exact: true });
  expect((await rescan.boundingBox())!.y).toBeGreaterThanOrEqual(0);
  expect(await page.locator(".main").evaluate((el) => el.scrollTop)).toBe(0);
  const title = page.locator(".crumbs .path");
  expect(await title.evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
  const button = page.getByRole("button", { name: "Unfold all" });
  await expect
    .poll(async () => (await button.boundingBox())!.height)
    .toBeLessThan(34);
});

const tabbed = (tab: "projects" | "tools", patch = {}) =>
  listSnap({
    tab,
    tabs: [
      { key: "projects", title: "Projects", items: 40, disk: 5000, marked: 0 },
      { key: "tools", title: "Tools & caches", items: 2, disk: 700, marked: 1 },
    ],
    lines: long().list!.lines,
    ...patch,
  });
const scrolled = (page: Page) =>
  page.locator(".scroll").evaluate((el) => el.scrollTop);
const scrollTo = async (page: Page, top: number) => {
  // Until its scroll event has been delivered, as it has when someone clicks.
  await page.locator(".scroll").evaluate(
    (el, y) =>
      new Promise((done) => {
        el.addEventListener("scroll", done, { once: true });
        el.scrollTop = y;
      }),
    top,
  );
  await expect.poll(() => scrolled(page)).toBe(top);
};

test("the parts of the page are tabs", async ({ page }) => {
  await open(page, tabbed("projects"));
  const tools = page.getByRole("tab", { name: /Tools & caches/ });
  await expect(tools).toContainText("2 items");
  await expect(tools).toContainText("700 B");
  await expect(tools).toContainText("1 marked");
  await expect(page.getByRole("tab", { name: /Projects/ })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await tools.click();
  expect(await sent(page)).toEqual([{ type: "set_tab", tab: "tools" }]);
  await open(page);
  await expect(page.getByRole("tab")).toHaveCount(0);
});

test("each tab keeps its own place", async ({ page }) => {
  await open(page, tabbed("projects"));
  await scrollTo(page, 600);
  await push(page, { ...tabbed("tools"), seq: 3 });
  await expect.poll(() => scrolled(page)).toBe(0);
  await scrollTo(page, 200);
  await push(page, { ...tabbed("projects"), seq: 4 });
  await expect.poll(() => scrolled(page)).toBe(600);
});

test("coming back to a list finds it as it was left", async ({ page }) => {
  await open(page, tabbed("projects"));
  const info = page.getByRole("button", { name: "Details of folder20" });
  await info.click();
  // As in the app: the details are open, at their width, when it is left.
  await push(page, { ...tabbed("projects", { detail: detail() }), seq: 2 });
  await expect
    .poll(async () => (await panel(page).boundingBox())!.width)
    .toBe(360);
  await scrollTo(page, 700);
  const base = snap().explorer;
  await push(page, snap({ seq: 3, explorer: { ...base, back: "caches" } }));
  await expect(page.getByRole("tab")).toHaveCount(0);
  await push(page, { ...tabbed("projects", { detail: detail() }), seq: 4 });
  await expect.poll(() => scrolled(page)).toBe(700);
  await expect(info).toHaveAttribute("aria-pressed", "true");
  await expect(panel(page)).toContainText("linked from two apps");
});

test("the Explorer offers the way back only while there is one", async ({
  page,
}) => {
  const base = snap().explorer;
  await open(page, snap({ explorer: { ...base, back: "caches" } }));
  const back = page.getByRole("button", { name: "Back to Caches & Projects" });
  await back.click();
  expect(await sent(page)).toEqual([{ type: "show", page: "caches" }]);
  await push(page, snap({ seq: 3 }));
  await expect(back).toHaveCount(0);
});

test("each cleanup page can be opened from the sidebar", async ({ page }) => {
  await page.goto("/");
  for (const name of ["Leftovers", "Uninstall", "Runtimes"])
    await page.getByRole("button", { name, exact: true }).click();
  expect(await sent(page)).toEqual(
    ["leftovers", "uninstall", "runtimes"].map((p) => ({
      type: "show",
      page: p,
    })),
  );
});

const uninstall = () =>
  listSnap(
    {
      lines: [
        groupLine("g1", "Safari", { apple: true, mtime: 0 }),
        groupLine("g2", "Toy", { running: true }),
        rowLine("r1", "Toy.app", { mtime: 0, locked: "running" }),
        rowLine("r2", "Application Support", { mtime: 1_700_000_000 }),
      ],
    },
    { screen: "uninstall" },
  );

test("Uninstall says when an app was last opened", async ({ page }) => {
  await open(page, uninstall());
  await expect(
    page.getByRole("columnheader", { name: "Opened" }),
  ).toBeVisible();
  await expect(
    page.getByRole("columnheader", { name: "Modified" }),
  ).toHaveCount(0);
  await expect(group(page, "Safari")).toContainText("never");
  await expect(row(page, "Toy.app")).toContainText("never");
  await expect(row(page, "Application Support")).toContainText("2023");
  await expect(group(page, "Safari")).toContainText("Apple's own");
  await expect(group(page, "Safari")).toHaveClass(/dim/);
  await expect(group(page, "Toy")).toContainText("running");
  await expect(row(page, "Toy.app").getByRole("checkbox")).toBeDisabled();
});

test("other pages keep Modified and never say never", async ({ page }) => {
  await open(page, { ...uninstall(), screen: "leftovers" });
  await expect(
    page.getByRole("columnheader", { name: "Modified" }),
  ).toBeVisible();
  await expect(page.getByText("never")).toHaveCount(0);
});

test("a tab shows the details of the row it has selected", async ({ page }) => {
  await open(page, tabbed("projects"));
  await page.getByRole("button", { name: "Details of folder20" }).click();
  const first = (await sent(page))?.[0];
  const other = tabbed("tools", { lines: [rowLine("t1", "cache")] });
  await push(page, { ...other, seq: 3 });
  await page.getByRole("button", { name: "Details of cache" }).click();
  // Back again: the bridge still has the row of the other tab.
  await push(page, { ...tabbed("projects"), seq: 4 });
  await expect.poll(async () => (await sent(page))?.at(-1)).toEqual(first);
});

const two = () =>
  listSnap({
    lines: [
      groupLine("g1", "~/dev/web"),
      rowLine("r1", "node_modules"),
      rowLine("r2", "Toy.app", { can_show: false }),
    ],
  });
const shown = { type: "show_in_explorer", id: "r1" };

test("the name and its chevron show the item in the Explorer", async ({
  page,
}) => {
  await open(page, two());
  await row(page, "node_modules")
    .getByRole("button", { name: "node_modules", exact: true })
    .click();
  await page.waitForTimeout(700);
  expect(await sent(page)).toEqual([shown]);
});

test("a double click on an item shows it, and no details flash", async ({
  page,
}) => {
  await open(page, two());
  await row(page, "node_modules").locator(".why").dblclick();
  await page.waitForTimeout(700);
  expect(await sent(page)).toEqual([shown]);
});

test("a single click on an item waits, then shows its details", async ({
  page,
}) => {
  await open(page, two());
  await row(page, "node_modules").locator(".why").click();
  expect(await sent(page)).toEqual([]);
  await expect.poll(() => sent(page)).toEqual([{ type: "inspect", id: "r1" }]);
});

test("a click still waiting is dropped with the page it was made on", async ({
  page,
}) => {
  await open(page, two());
  await row(page, "node_modules").locator(".why").click();
  await push(page, snap({ seq: 3 }));
  await page.waitForTimeout(700);
  expect(await sent(page)).toEqual([]);
});

test("an item outside the scan is not a way into the Explorer", async ({
  page,
}) => {
  await open(page, two());
  const toy = row(page, "Toy.app");
  await expect(
    toy.getByRole("button", { name: "Toy.app", exact: true }),
  ).toHaveCount(0);
  await toy.locator(".why").click();
  expect(await sent(page)).toEqual([{ type: "inspect", id: "r2" }]);
  await push(page, {
    ...two(),
    list: { ...two().list!, detail: detail({ id: "r2" }) },
  });
  await expect(
    panel(page).getByRole("button", { name: "Show in Explorer" }),
  ).toBeDisabled();
});

test("the rest of a double click that led here opens nothing", async ({
  page,
}) => {
  await open(page, two());
  const base = snap().explorer;
  const next = snap({ seq: 3, explorer: { ...base, back: "caches" } });
  await page.evaluate(async (s) => {
    window.__fake!.push(s);
    await new Promise((r) => requestAnimationFrame(r));
    document
      .querySelector('.table .row[data-name="Developer"]')!
      .dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  }, next);
  expect(await sent(page)).toEqual([]);
});
