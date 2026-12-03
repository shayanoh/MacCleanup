import { expect, test as base, type Page } from "@playwright/test";
import { sample } from "../src/transport.fake";
import type {
  HomeView,
  LineView,
  ListView,
  ReviewView,
  Snapshot,
  TimeMachineView,
} from "../src/types";

/** Every test also fails on a page error or a policy violation. */
export const test = base.extend<{ clean: void }>({
  clean: [
    async ({ page }, use) => {
      const problems: string[] = [];
      page.on("pageerror", (e) => problems.push(String(e)));
      page.on("console", (m) => {
        if (m.type() === "error") problems.push(m.text());
      });
      await use();
      expect(problems).toEqual([]);
    },
    { auto: true },
  ],
});
export { expect };

export const snap = (patch: Partial<Snapshot> = {}): Snapshot => ({
  ...structuredClone(sample),
  seq: 2,
  ...patch,
});

export const push = (page: Page, s: Snapshot) =>
  page.evaluate((next) => window.__fake?.push(next), s);

export const sent = (page: Page) => page.evaluate(() => window.__fake?.sent);

/** What was sent, without the Explorer's note of the row being looked at. */
export const acted = async (page: Page) =>
  (await sent(page))?.filter((c) => c.type !== "inspect");

type ReviewDialog = {
  id: number;
  needs_y: boolean;
  kind: "review";
} & ReviewView;

export const review = (
  patch: Partial<ReviewView> = {},
  id = 7,
): ReviewDialog => ({
  id,
  needs_y: false,
  kind: "review",
  items: [
    {
      path: "/Users/demo/.cargo",
      size: 1,
      disk: 12_000_000_000,
      safety: "safe",
      needs_admin: false,
    },
  ],
  more: 0,
  commands: [],
  size: 1,
  disk: 12_000_000_000,
  frees: 12_000_000_000,
  free_now: 120_000_000_000,
  problems: [],
  commands_shown: false,
  docker: null,
  snapshots: null,
  ...patch,
});

export const tray = (patch: Partial<Snapshot["tray"]> = {}) => ({
  ...sample.tray,
  ...patch,
});

export const command = (n: number) => ({
  tool: "pnpm",
  line: `pnpm store prune ${n}`,
  program: "/opt/pnpm",
  up_to: 1000,
  figure: null,
  warn: null,
  can_force: false,
  force: false,
});

type RowLine = Extract<LineView, { kind: "row" }>;
type GroupLine = Extract<LineView, { kind: "group" }>;

export const rowLine = (
  id: string,
  name: string,
  patch: Partial<RowLine> = {},
): RowLine => ({
  kind: "row",
  id,
  name,
  hits: [],
  safety: "safe",
  is_dir: true,
  can_show: true,
  command: null,
  regen: "comes back on the next install",
  mark: "unmarked",
  locked: null,
  kept: false,
  queued: false,
  scanning: null,
  size: 2000,
  disk: 3000,
  frees: 2500,
  mtime: 1_700_000_000,
  share: 0.5,
  ...patch,
});

export const groupLine = (
  id: string,
  title: string,
  patch: Partial<GroupLine> = {},
): GroupLine => ({
  kind: "group",
  id,
  title,
  subtitle: "a project",
  hits: [],
  open: true,
  items: 3,
  marked: 0,
  size: 4000,
  disk: 6000,
  frees: 5000,
  mtime: 1_700_000_000,
  apple: false,
  running: false,
  ...patch,
});

/** One section, an open group with three kinds of row, and a folded group. */
export const listView = (patch: Partial<ListView> = {}): ListView => ({
  sort: "disk",
  reversed: false,
  filter: "",
  tabs: [],
  tab: null,
  items: 4,
  size: 8000,
  disk: 12000,
  shown: 3,
  lines: [
    {
      kind: "section",
      id: "s1",
      section: "projects",
      title: "PROJECTS",
      disk: 12000,
      marked: 0,
      frees: null,
      waiting: false,
    },
    groupLine("g1", "~/dev/web"),
    rowLine("r1", "node_modules"),
    rowLine("r2", "pnpm store", {
      is_dir: false,
      command: "pnpm store prune",
      frees: 1000,
    }),
    rowLine("r3", "dist", { kept: true, queued: true }),
    groupLine("g2", "~/dev/old", { open: false, items: 1 }),
  ],
  more: 0,
  empty: null,
  detail: null,
  graph: [],
  ...patch,
});

export const listSnap = (
  list: Partial<ListView> = {},
  patch: Partial<Snapshot> = {},
): Snapshot => snap({ screen: "caches", list: listView(list), ...patch });

export const homeView = (patch: Partial<HomeView> = {}): HomeView => ({
  total: 994e9,
  free: 120e9,
  yours: 410e9,
  yours_label: "your folder",
  also: 38e9,
  other: 464e9,
  scanning: false,
  files: 2_100_000,
  bytes: 430e9,
  disk: 410e9,
  denied: 0,
  folders: ["Library", "Developer", "programming", "Movies", "Downloads"].map(
    (name, i) => ({
      id: `h${i}`,
      name,
      size: (70 - i * 12) * 1e9,
      disk: (61 - i * 11) * 1e9,
      share: 1 - i * 0.2,
    }),
  ),
  reminders: [
    { page: "time_machine", text: "38 GB of your files are also in snapshots" },
    { page: "docker", text: "Docker's disk takes 64 GB on this Mac" },
    {
      page: "tobedeleted",
      text: "To Be Deleted holds 4.2 GB, empty it to free the space",
    },
  ],
  ...patch,
});

export const homeSnap = (
  home: Partial<HomeView> = {},
  patch: Partial<Snapshot> = {},
): Snapshot => snap({ screen: "home", home: homeView(home), ...patch });

type SnapRow = TimeMachineView["rows"][number];

export const snapRow = (
  id: string,
  when: string,
  patch: Partial<SnapRow> = {},
): SnapRow => ({
  id,
  when,
  kind: "Time Machine",
  markable: true,
  marked: false,
  state: "not_measured",
  text: "not measured",
  ...patch,
});

const systemRow = snapRow("s9", "com.apple.os.update-3D4C8E1F9A", {
  kind: "system, kept",
  markable: false,
  state: "blank",
  text: "-",
});

export const tmView = (
  patch: Partial<TimeMachineView> = {},
): TimeMachineView => ({
  headline: "2 snapshots · what deleting them frees is not measured yet",
  also: "38.0 GB of your files are also in snapshots: deleting those files frees nothing until the snapshots are gone",
  work: null,
  free_now: 120e9,
  free_start: 118e9,
  settling: false,
  count: 2,
  marked: 0,
  rows: [
    snapRow("s1", "2026-12-01 09:00:12"),
    snapRow("s2", "2026-12-02 09:00:40"),
    systemRow,
  ],
  empty: null,
  failed: false,
  ...patch,
});

export const tmSnap = (
  tm: Partial<TimeMachineView> = {},
  patch: Partial<Snapshot> = {},
): Snapshot =>
  snap({ screen: "time_machine", time_machine: tmView(tm), ...patch });
