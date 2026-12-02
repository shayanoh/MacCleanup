# GUI phase 3c (Home and Time Machine) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A new Home in both apps, the Time Machine page in the desktop app, and truthful wording of the snapshot figures.

**Architecture:** Figures and sentences live in the shared core (`session/home.rs`, `snapshots/describe.rs`); the terminal draws them with `ratatui`, the bridge turns them into serde views, two new Svelte pages draw those. Desktop pages are built only after the owner approves mockups (Task 4).

**Tech Stack:** Rust 2024, ratatui 0.30, Tauri 2, Svelte 5, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-03-gui-phase3c-home-timemachine-design.md` (sections cited as §n).

## Global Constraints

- All of `CLAUDE.md`; `cargo fmt`; `cargo clippy --all-targets -- -D warnings`, also with `--features gui`.
- No new dependency. `session/` and `snapshots/describe.rs` use no `ratatui`, `ui`, `input`, `glyphs`, `anim`, `app` (`tests/session_is_ui_free.rs`).
- Real `tmutil` and Docker never run in tests (`FakeRunner`); sandboxes only; binaries get a throwaway `HOME`.
- Nothing slow on the UI thread; background figures go through `bg::Latest`, never a new job while one is `pending`.
- The page sends only opaque ids from the last snapshot; no `{@html}`; `types.ts` mirrors the bridge.
- In `gui-web`: `pnpm format`, `pnpm check`, `pnpm build` **before** `pnpm test` (tests run against `dist`), then `pnpm exec playwright test --browser webkit`; `dist` is committed.
- Sizes: terminal `fmt::human_size`, GUI `bridge::page_size`, passed as `SizeWords`.
- Commits end with the session's attribution lines.

## Review Focus

- A snapshot figure shown as what a delete frees, or added into "if cleaned": every such place says "holds", "also in snapshots" or "at least"/"can free more" (Tasks 3, 6).
- Disk bar with clones or during a scan: slices never exceed the used space and never underflow (Task 1).
- A folder list that reorders mid-scan: a click or Enter opens what was drawn, not the row now at that position (Tasks 2, 5).
- A snapshot that disappears while marked, queued or being measured: the mark and queue drop it, an old id is refused (Task 6).
- Narrow windows and short terminals: reminders, progress and Measure stay reachable and nothing jumps (Tasks 2, 7, 8).

---

### Task 1: Home figures in the core

**Files:**
- Create: `src/session/home.rs`
- Modify: `src/session/mod.rs` (field `home: HomeState`, `total_space: u64` from `volume::total_space(&root.path).unwrap_or(0)`), `src/session/poll.rs`

**Interfaces (Produces):**
```rust
pub const HOME_FOLDERS: usize = 5;
pub struct DiskSplit { pub yours: u64, pub also: u64, pub other: u64 }
pub fn split(total: u64, free: u64, yours: u64, also: u64) -> DiskSplit;
pub struct HomeFolder { pub path: PathBuf, pub name: OsString, pub size: u64, pub disk: u64 }
pub enum ReminderKind { Snapshots, Docker, Held }
pub struct Reminder { pub kind: ReminderKind, pub bytes: u64 }
pub fn reminder_text(r: &Reminder, size: SizeWords, holding: &str) -> String;
pub struct HomeSummary {
    pub total: u64, pub free: u64, pub split: DiskSplit,
    pub exact: bool,                 // footprints are in
    pub root_label: Option<String>,  // None when the root is the home folder
    pub folders: Vec<HomeFolder>, pub reminders: Vec<Reminder>,
    pub files: u64, pub bytes: u64, pub scanned_disk: u64,
    pub scanning: bool, pub denied: usize,
}
impl Session {
    pub fn home_summary(&self) -> HomeSummary;
    pub fn also_in_snapshots(&self) -> u64;
    pub(crate) fn poll_home(&mut self);   // from Session::poll
}
```
`SizeWords` moves to `fmt.rs`; `docker::describe` re-exports it.

- [ ] **Step 1: Failing tests** in `src/session/home.rs` (use `testutil::session`, `testutil::clone_file`):
  - `split_never_exceeds_the_used_space`: `split(100, 40, 90, 95)` → `yours 60, also 60, other 0`; `split(100, 40, 20, 5)` → `20, 5, 40`; `split(0, 0, 10, 1)` → all 0.
  - `cloned_data_is_counted_once_when_idle`: sandbox with `a/f` (1 MB) cloned to `b/f`; after idle and polling, `exact` and `split.yours < 1.5 MB` (needs an unclamped volume; real totals do).
  - `the_five_biggest_folders_come_first`: seven folders of different sizes → five, descending, files at the root not listed.
  - `reminders_only_above_zero_and_in_order`: no `Docker.raw`, nothing held → empty; with a sparse-written `Docker.raw` (path as in `docker::cli` tests) and `accounting.record_soft_delete` → `[Docker, Held]`.
  - `figures_follow_a_rescan_and_do_not_pile_up`: while `home.job.pending`, repeated `poll` leaves `spawned` unchanged; after adding a file and `rescan_everything`, `yours` grows.
  - `reminder_words`: for sizes worded "38 GB": `"38 GB of your files are also in snapshots"`, `"Docker's disk takes 38 GB on this Mac"`, `"ToBeDeleted holds 38 GB, empty it to free the space"` (`holding = "ToBeDeleted"`).
- [ ] **Step 2:** `cargo test session::home` → FAIL (module missing).
- [ ] **Step 3: Implement** (§5, §6). `HomeState { job: Latest<Figures>, key: Option<Key>, vm_disk: Option<u64>, vm_read: Option<u64> }`, `Figures { root: Space, folders: Vec<(PathBuf, u64)> }`. The job runs `Scanner::view()` → `space_of_set(&[root])` and `spaces_of(&root.children())`. Poll only while `screen_shown` is `Home` or `Snapshots`; spawn only when idle, not pending, and `Key` = (`scan_epoch`, root `Arc` pointer, stats files, stats disk) changed; a busy scanner clears the key. Without figures: `root.disk()` and `root.snapshot_held()`. `vm_disk_allocated(policy.home())` on the first poll and then every 20 ticks.
- [ ] **Step 4:** `cargo test session::` and `cargo test --test session_is_ui_free` → PASS.
- [ ] **Step 5:** Commit `feat: Home's figures in the session core`.

### Task 2: The terminal's new Home

**Files:**
- Modify: `src/ui/home.rs`, `src/ui/mod.rs` (clear `home_hits`), `src/app.rs` (move, click, enter on Home), `src/glyphs.rs` (four bar glyphs, distinct in ASCII: `#`, `%`, `=`, `.`)
- Test: `tests/render.rs`, `src/app.rs` unit tests, `scripts/smoke_pty.py`
- Docs: `docs/features.md`, `docs/keys.md`, `CHANGELOG.md`

**Interfaces:** Consumes Task 1. Produces on `App`: `home_sel: Option<HomeRow>`, `home_hits: Vec<(Rect, HomeRow)>` (written by `ui::draw` in drawn order), `pub enum HomeRow { Folder(PathBuf), Reminder(ReminderKind) }`, `fn open_home_row(&mut self, row: HomeRow)`.

- [ ] **Step 1: Failing tests.**
  - render: Home shows `your folder`, `everything else`, `free`, `Biggest folders`; a reminder line `ToBeDeleted holds` when something is held; in ASCII mode the bar uses `#` and `.` only from the four glyphs and no non-ASCII; at 60x14 with a reminder and the Full Disk Access warning both are drawn.
  - app: `down_and_enter_open_the_second_folder` (focus main; screen Explorer, `current().path` ends with it); `one_click_on_a_folder_opens_it`; `a_reminder_opens_its_page` (Held → `Screen::Holding`); `enter_opens_what_was_drawn_after_a_reorder` (select, change sizes and rescan, draw, Enter → the same path); `a_folder_gone_since_it_was_drawn_says_so` (notice, still Home); `the_first_enter_from_the_menu_only_moves_focus`.
- [ ] **Step 2:** `cargo test home` → FAIL.
- [ ] **Step 3: Implement** (§6 "Terminal"). Layout top to bottom: free line, split bar, legend, used/pending, scan line, folders, reminders, warning; folders take what the reminders and warning leave. Cursor moves over `home_hits` order; `home_sel` names a row by identity and falls back to the first. Opening a folder: `stack = [root, root.subdir(path)]`, filter reset, cursor 0, `goto(Explorer)`; missing → notice "That folder is not in the scan any more".
- [ ] **Step 4:** `cargo test`, `cargo build && python3 -I scripts/smoke_pty.py target/debug/maccleanup` (add a step: on Home, `Enter` twice opens a folder in the Explorer) → PASS.
- [ ] **Step 5:** Docs (Home paragraph, Home keys), CHANGELOG under Unreleased. Commit `feat: Home shows the disk split, opens folders and reminds`.

### Task 3: Snapshot words, and the terminal's Time Machine page

**Files:**
- Create: `src/snapshots/describe.rs` (add `pub mod describe;` in `src/snapshots.rs`)
- Modify: `src/ui/snapshots.rs`, `src/ui/dialogs.rs` (~line 301), `src/session/snapshots.rs`
- Test: unit tests in `describe.rs`, `tests/render.rs`
- Docs: `docs/features.md` ("Time Machine"), `docs/safety.md` or `known-limits.md` if they quote the old line, `CLAUDE.md` (Time Machine rule, code map), `CHANGELOG.md`

**Interfaces (Produces):**
```rust
pub fn when(date: &str) -> String;
pub fn held_range(h: &Held, size: SizeWords) -> String;
pub fn count(n: u64) -> String;
pub fn kind(s: &Snapshot) -> &'static str;            // "Time Machine" | "system, kept"
pub enum Cell { Blank, NotMeasured, Queued, Waiting, Mounting,
                Measuring { files: u64, bytes: u64 }, Measured(Held) }
pub fn cell(state: &SnapState, s: &Snapshot) -> Cell;
pub fn headline(state: &SnapState, size: SizeWords) -> String;
pub fn also_line(bytes: u64, size: SizeWords) -> Option<String>;
pub struct Measuring { pub index: u64, pub of: u64, pub files: u64, pub bytes: u64, pub secs: u64, pub queued: usize }
pub fn measuring(state: &SnapState, tick: u64) -> Option<Measuring>;
pub fn empty(state: &SnapState) -> Option<(String, bool)>;   // (words, is an error)
pub fn marked_words(state: &SnapState, ids: &BTreeSet<String>, size: SizeWords) -> Option<Marked>;
pub struct Marked { pub items: usize, pub measured: Option<String>, pub unmeasured: usize }
pub fn command_figure(state: &SnapState, id: &str, size: SizeWords) -> Option<String>;  // None: not a snapshot
// Session:
pub fn set_all_snapshots(&mut self, marked: bool);
```

- [ ] **Step 1: Failing tests** (exact words, §7):
  - `headline`: 3 Time Machine snapshots, none measured → `"3 snapshots · what deleting them frees is not measured yet"`; one → `"1 snapshot · …"`; two of three measured → `"measured 2 of 3: about <range> added up; deleting them can free more (data two share is in neither)"`.
  - `also_line(0, s) == None`; otherwise `"<n> of your files are also in snapshots: deleting those files frees nothing until the snapshots are gone"`.
  - `command_figure`: measured → `"holds about <high> of its own"`; unmeasured → `"size not measured"`; `"store"` → `None`.
  - `cell`: queued, waiting, mounting (running, 0 files), measuring, measured, not measured, system (`Blank`).
  - session: `set_all_snapshots(true)` twice keeps all marked; `false` clears only snapshot marks.
  - render: the Time Machine page shows the headline and the "also in snapshots" line and no longer `held by snapshots`; a review of an unmeasured snapshot shows `size not measured` and no `up to 0`. The `held by snapshots` expectations of the Explorer and details panes stay.
- [ ] **Step 2:** `cargo test snapshot` → FAIL.
- [ ] **Step 3: Implement**: move `range`, `pretty`, `count`, the cell and status words out of `ui/snapshots.rs`; the terminal's strings for cells and status stay as they are. The page gains one row (headline, free, also, status, header): `list_top = inner.y + 5`, `list_rows = inner.height - 6`. The total uses `session.also_in_snapshots()`.
- [ ] **Step 4:** `cargo test`, clippy, `smoke_pty.py` → PASS.
- [ ] **Step 5:** Docs and CHANGELOG ("Fixed: the Time Machine page's total read as what deleting snapshots frees"). Commit `fix: say what the snapshot figures really mean`.

### Task 4: Mockups, then stop for approval

**Files:** Create `gui-web/mockups/home.html`, `gui-web/mockups/home.js` (reuse `mock.css`, `mock.js` helpers and `../src/app.css`, as `docker.html` does).

- [ ] **Step 1:** Build clickable mockups: Home (idle, scanning, Full Disk Access warning, reminders present and absent) and Time Machine (nothing measured, measuring with a queue, some measured and marked with the tray, snapshot-only review, finish while space settles, empty and error), night and day, usable at 900 px.
- [ ] **Step 2:** Screenshot each state with Playwright into the scratchpad and look at them; fix what overlaps, clips or jumps.
- [ ] **Step 3:** `pnpm format`; commit `docs(gui): mockups of Home and Time Machine`.
- [ ] **Step 4: STOP.** Ask the owner to open and approve the mockups (§10). Tasks 7 and 8 follow what they approve; record changes in the spec.

### Task 5: Bridge for Home

**Files:**
- Create: `src/bridge/home.rs`
- Modify: `src/bridge/mod.rs` (`PageName::Home` → `"home"`, `Screen::Home`, `list()` None; `Command::OpenHomeFolder { id }`; `Snapshot::home`; `no_folder` includes it), `src/bridge/snapshot.rs`, `gui-web/src/types.ts`, `transport.fake.ts`, `format.ts` (`pageTitles.home`, `.time_machine`: it is a `Record<PageName, string>`); rebuild and commit `dist`

The app does not open on Home yet: the page has no Home until Task 7.

**Interfaces (Produces):**
```rust
pub struct HomeView { pub total: u64, pub free: u64, pub yours: u64, pub yours_label: String,
    pub also: u64, pub other: u64, pub scanning: bool, pub files: u64, pub bytes: u64,
    pub disk: u64, pub denied: usize, pub folders: Vec<HomeFolderView>, pub reminders: Vec<ReminderView> }
pub struct HomeFolderView { pub id: String, pub name: String, pub size: u64, pub disk: u64, pub share: f64 }
pub struct ReminderView { pub page: &'static str /* "time_machine" | "docker" | "tobedeleted" */, pub text: String }
```
`PageName::TimeMachine` → `"time_machine"`, `Screen::Snapshots`, is added here too (Task 6 fills its view).

- [ ] **Step 1: Failing tests**: `home_is_sent_only_while_shown_and_lists_no_folder`; `a_home_folder_opens_in_the_explorer_with_the_way_back` (`back == Some("home")`, `explorer.path` ends with it, `Up` reaches the root); `an_unknown_or_old_folder_id_is_refused` (`UnknownRow`; also after leaving Home); `held_reminder_says_to_be_deleted_with_spaces` (`holding = "To Be Deleted"`); `rescan_on_home_scans_everything`.
- [ ] **Step 2:** `cargo test --features gui bridge::` → FAIL.
- [ ] **Step 3: Implement.** Folder ids hash the path (as line ids do) into a table replaced each snapshot and cleared on leaving. `yours_label`: "your folder", else the root's cleaned name. Names through `clean_name`. Opening uses `scan::chain_to(&self.stack[0], &path)`.
- [ ] **Step 4:** `cargo test --features gui`, clippy both ways, `pnpm check`, `pnpm build`, `pnpm test` → PASS.
- [ ] **Step 5:** Commit `feat(gui): the bridge sends Home`.

### Task 6: Bridge for Time Machine, tray, review and finish

**Files:**
- Create: `src/bridge/timemachine.rs`
- Modify: `src/bridge/mod.rs`, `src/bridge/docker.rs` (`tray_view`), `src/bridge/dialogs.rs`, `gui-web/src/types.ts`, `transport.fake.ts`

**Interfaces (Produces):**
```rust
pub struct TimeMachineView { pub headline: String, pub also: Option<String>,
    pub work: Option<WorkView>,   // reading, or "measuring 1 of 2 · 42s"
    pub free_now: u64, pub free_start: u64, pub settling: bool,
    pub count: usize, pub marked: usize,
    pub rows: Vec<SnapRowView>, pub empty: Option<String>, pub failed: bool }
pub struct SnapRowView { pub id: String, pub when: String, pub kind: &'static str,
    pub markable: bool, pub marked: bool,
    pub state: &'static str, /* "blank"|"not_measured"|"queued"|"waiting"|"measuring"|"measured";
                                Cell::Mounting is "measuring" with text "mounting…" */
    pub text: String }
// Commands: MarkSnapshots { marked: bool }, Measure { id: Option<String> };
//           ToggleMark { page: "time_machine", id }
// TrayView  += snapshots: usize, snapshot_gain: Option<String> ("≥ 2.1 GB" (low end) | "not measured"),
//              snapshot_note: Option<String>
// ReviewView += snapshots: Option<{ items: usize, note: String, only: bool }>
// CommandView += figure: Option<String>      (from describe::command_figure)
// Finish += settling: bool; free_after = session.free_now
```

- [ ] **Step 1: Failing tests** (`FakeRunner` with the DATES/SYSTEM answers of `app/snappage.rs` tests): rows oldest first then system's, system not markable and toggling it only leaves a notice; `a_date_or_an_old_id_is_refused` (`"2026-11-06-020608"`, `"snapshot:2026-11-06-020608"`, an id of a vanished snapshot); `mark_snapshots_twice_stays_marked`; measure one then another while running → queued state; `measure {null}` while all measured/queued leaves the session's notice; tray with only snapshots: `marked 2, snapshot_gain "not measured"`, `frees` figure not including them; once measured, `snapshot_gain` is `"≥ "` + the summed low end and `snapshot_note` contains `"added up"`; review of snapshots only has `snapshots.only` and commands with `figure`; confirm asks natively and lists `tmutil deletelocalsnapshots`; finish `free_after` follows `free_now` and `settling` is true while `Settle` runs; no Explorer listing on this page; `rescan` rereads.
- [ ] **Step 2:** `cargo test --features gui bridge::` → FAIL.
- [ ] **Step 3: Implement** with Task 3's words and `page_size`. Row ids hash the snapshot name; resolve to the `Snapshot` in a table of the last view, then call `toggle_snapshot` / `measure(vec![date])`. `only` (tray and review): no folder items and every command is a snapshot's; with Docker and snapshots only, Docker's figure leads and the snapshot words join the text.
- [ ] **Step 4:** `cargo test --features gui`, clippy both ways, `pnpm check` → PASS.
- [ ] **Step 5:** Commit `feat(gui): the bridge for Time Machine, and snapshot figures kept apart`.

### Task 7: The Home page

**Files:**
- Create: `gui-web/src/Home.svelte`
- Modify: `App.svelte` (nav `Home` → `"home"`, branch on `snapshot.home`), `src/bin/maccleanup-gui/main.rs` (after building the bridge: show `PageName::Home`), `app.css`, `Warnings.svelte` (optional `denied` count)
- Test: `gui-web/tests/home.spec.ts` (new; helpers in `tests/app.ts`: `homeSnap(patch)`)

- [ ] **Step 1: Failing tests**: legend names the slices and "also in snapshots"; a click on a folder row sends `{type:"open_home_folder", id}` once (a double click sends one: ignore `event.detail > 1`); reminders send `show` with their page; no reminders, no rows; scanning shows the spinner and the scan line keeps its height when the scan ends (positions of the table equal); total 0 draws no bar; the warning shows with the count; Rescan sends `{type:"rescan", all:true}`; "← Back to Home" on the Explorer; at 900x700 every reminder is reachable by scrolling and nothing overlaps.
- [ ] **Step 2:** `pnpm build && pnpm test home.spec.ts` → FAIL.
- [ ] **Step 3: Implement** as the approved mockup; folder and reminder rows are `<button>`s; bar widths clamped to 0–100%.
- [ ] **Step 4:** `pnpm format && pnpm check && pnpm build && pnpm test && pnpm exec playwright test --browser webkit` → PASS.
- [ ] **Step 5:** Commit with `dist`: `feat(gui): the Home page`.

### Task 8: The Time Machine page

**Files:**
- Create: `gui-web/src/TimeMachine.svelte`
- Modify: `App.svelte` (nav, branch), `Tray.svelte`, `Dialog.svelte`, `app.css`
- Test: `gui-web/tests/timemachine.spec.ts`, `tests/dialogs.spec.ts`

- [ ] **Step 1: Failing tests**: columns and rows (`role="row"` with inner buttons that stop propagation, as `List.svelte`'s `only`); click on row or box sends `toggle_mark` with `page:"time_machine"` once; system row dimmed, no box, no Measure; band box sends `mark_snapshots` with the wanted state; row "Measure" sends `{type:"measure", id}` and does not toggle the mark; "Measure all" sends `id: null`; measuring, queued and measured states; nothing moves when `work` appears and goes (1440 and 900 wide, as `docker.spec.ts` does); empty and error words; tray with only snapshots shows `snapshot_gain` beside "at least, by deleting the marked snapshots" and no "free becomes"; mixed tray keeps the Mac figure first; review of snapshots only has no "+0 B", each command shows its `figure`; finish shows "space is being released, updating" while `settling`.
- [ ] **Step 2:** `pnpm build && pnpm test timemachine.spec.ts dialogs.spec.ts` → FAIL.
- [ ] **Step 3: Implement** as the approved mockup, reusing `.stats.steady` + `Reading`, `Marked`, `Tray`. Reading the snapshots and measuring both go through `work`.
- [ ] **Step 4:** the full `gui-web` run as in Task 7 → PASS.
- [ ] **Step 5:** Commit with `dist`: `feat(gui): the Time Machine page`.

### Task 9: Documents and the whole check

- [ ] **Step 1:** `CLAUDE.md` (code map: `session/home.rs`, `bridge/home.rs`, `bridge/timemachine.rs`, the two Svelte pages; GUI paragraph: only 3d and 4 left), `README.md` if it lists the GUI's pages, `docs/features.md`, `known-limits.md`, `development.md`, `docs/superpowers/plans/2026-12-01-gui-roadmap.md` (3c built), `CHANGELOG.md`.
- [ ] **Step 2:** `cargo fmt --check`, clippy and `cargo test` with and without `--features gui`, `smoke_pty.py`, `pnpm format:check`, rebuilt `dist` equals the committed one, `cargo build --features gui --bin maccleanup-gui` → all PASS.
- [ ] **Step 3:** Commit `docs: GUI phase 3c`. Report what needs checking by hand (§11, real window and real snapshots).
