# GUI phase 3b (Docker and its file browser) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task (the owner chose inline execution). Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The Docker page and "Look inside" in `maccleanup-gui`, behaving as the terminal app's.

**Architecture:** Docker figures and details now in `src/ui/docker.rs` move to `src/docker/describe.rs`, used by both front ends. A new `src/bridge/docker.rs` turns `DockerView::lines` and `BrowseState` into snapshot views and takes commands by opaque ids. Two new Svelte components reuse the global CSS and existing pieces.

**Tech Stack:** Rust 2024, ratatui 0.30, Tauri 2, Svelte 5, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-02-gui-phase3b-docker-design.md`

## Global Constraints

- All of `CLAUDE.md`: safety, Docker, accounting, responsiveness, trust boundary.
- The page sends no path, command or Docker id; only opaque ids from the last snapshot. No `{@html}`.
- A Docker marking, figure, safety or filter rule exists once, in `session/` or `docker/`.
- The terminal app behaves and draws as before.
- Same styling as the pages built: global classes and tokens of `gui-web/src/app.css`, night and day.
- Real Docker never runs in tests (`FakeRunner`, `tests/fixtures/docker/`, fake transport).
- Dependencies only through `cargo add` / `pnpm add`; `cargo fmt`, `pnpm format`.
- **Gate:** after Task 3 stop. Tasks 4 on need the owner's approval of the mockups.

## Review Focus

- Docker stops or errors while the page or browser is open: the reason shows, nothing stale can be marked (Task 5 test).
- A re-read of Docker removes the inspected or marked item: no panic, the id is refused (Task 5).
- Names, tags, commands and file names with control characters or markup: shown cleaned, never as HTML (Tasks 5, 6, 8).
- A second "look inside" or folder click while a listing loads, or a command sent twice: one navigation, refused otherwise (Task 6).
- A review with a blocker: no native question, buttons disabled, nothing runs (Task 7).

---

### Task 1: Pin what the terminal's Docker page draws

**Files:** Modify `tests/render.rs`.

- [ ] **Step 1:** Add `docker_trim_details_say_what_can_come_back` (cursor on `vm:trim` with `docker_screen_with(Nerd, DOCKER_DF, true, true)`: contains `fstrim`, `can come back`) and `docker_section_details_say_what_space_marks` (cursor on `section:images`: contains `safe to remove in bulk`).
- [ ] **Step 2:** `cargo test --test render docker` passes.
- [ ] **Step 3:** Temporary test (not committed) `dump_docker`: for Nerd and Ascii, for every line of the list with every layer list open, with and without marks, render at 210x50 and 100x30 and append to the file named by `$DOCKER_DUMP`. Run with `DOCKER_DUMP=<scratchpad>/before.txt`.
- [ ] **Step 4:** Commit the two tests.

### Task 2: Move the shared Docker logic to `src/docker/describe.rs`

**Files:** Create `src/docker/describe.rs`; modify `src/docker/mod.rs`, `src/ui/docker.rs`.

**Interfaces — Produces** (no `ratatui`, `glyphs` or `ui`):

```rust
pub fn safety_of(f: &ItemFacts) -> Safety;
pub fn layer_ref(key: &str) -> Option<(&str, usize)>;
pub fn state_word(s: ContainerState) -> &'static str;

pub struct SectionFigures { pub count: usize, pub size: u64, pub marked: usize,
    /// `None`: nothing marked, or Docker not read.
    pub frees: Option<u64> }
pub fn section_figures(dock: &DockerState, marked: &BTreeSet<ItemId>, sec: DSection) -> SectionFigures;
/// For each line, the summed size of the top-level items of its section.
pub fn share_totals(lines: &[DLine], a: &Analysis) -> Vec<u64>;

pub enum RowFrees { None, Shared, Exact(u64), AtMost(u64) }
pub struct RowFacts { pub label: String, pub tags: Vec<&'static str>,
    pub size: Option<u64>, pub frees: RowFrees,
    /// (time, worked out from containers)
    pub last_used: Option<(i64, bool)>, pub created: Option<i64>,
    pub safety: Safety, pub refused: bool, pub markable: bool, pub is_layer: bool }
/// `None` for a section band.
pub fn row_facts(dock: &DockerState, line: &DLine) -> Option<RowFacts>;

/// Line indexes of the top-level items with a size in the section starting at `section_at`.
pub fn graph_lines(lines: &[DLine], a: &Analysis, section_at: usize) -> Vec<usize>;

pub enum Detail { Title { name: String, safety: Safety }, Heading(String),
    /// A path or id: cut from the start.
    Id(String), Text(String), Dim(String), Warn(String), Good(String),
    Bad(String), Marked(String), Blank }
pub fn details(dock: &DockerState, marked: &BTreeSet<ItemId>, line: &DLine,
    now: i64, dot: &str, ellipsis: &str) -> Vec<Detail>;

pub fn totals_text(d: &DockerData, dot: &str) -> String;      // "N images · N volumes · ... in use inside Docker"
pub fn vm_text(d: &DockerData, dot: &str) -> Option<String>;  // "VM disk X on disk, Y in use inside (Z not given back)"
pub fn empty_reason(dock: &DockerState, filtering: bool, ellipsis: &str) -> String;
```

- [ ] **Step 1:** Unit tests in `describe.rs` on `testdata`: `a_dangling_image_and_a_cache_record_are_safe`, `a_shared_layer_says_shared`, `a_container_has_no_size_or_frees`, `the_trim_row_frees_at_most`, `a_section_counts_no_containers`.
- [ ] **Step 2:** Move the logic; `ui/docker.rs` only styles it (cutting to width, glyphs, colours stay there).
- [ ] **Step 3:** `cargo test`, `cargo clippy --all-targets -- -D warnings`; with the temporary test again, `DOCKER_DUMP=<scratchpad>/after.txt` and `cmp before.txt after.txt` is silent. Remove the temporary test.
- [ ] **Step 4:** `cargo build && python3 -I scripts/smoke_pty.py target/debug/maccleanup`; commit.

### Task 3: Clickable mockups (GATE)

**Files:** Create `gui-web/mockups/docker.html`, `gui-web/mockups/docker.js`.

Static page linking `../src/app.css`, using the class names of `List.svelte`, `ListInspector.svelte`, `Explorer.svelte`, `Tray.svelte` and `Dialog.svelte`; made-up data. Any rule the Docker page needs beyond `app.css` goes in one `<style>` block, to move into `app.css` in Task 8.

- [ ] **Step 1:** Docker view: VM disk strip, three tabs, graph (treemap), table with Name, Size, Frees, Last used, Created, tree and layers, tags, inspector, tray with the "inside Docker" figure.
- [ ] **Step 2:** Look inside (name, chevron, double click): breadcrumbs, graph, Name, Size, Modified, read-only line, Back. Review dialog with commands and one blocker (confirm disabled). `?theme=day`, `#inside`, `#review`.
- [ ] **Step 3:** Open each state with the playwright MCP, screenshot night and day, fix what differs from the app.
- [ ] **Step 4:** Commit. **Stop: ask the owner to approve.**

---

### Task 4: Session and view additions

**Files:** Modify `src/session/docker.rs`, `src/docker/view.rs`.

**Produces:** `Session::docker_set_needed(&mut self, key: &str, marked: bool)` (same notices as `docker_mark_needed_by`, which now calls it with `!all_marked`); `DockerView::reversed: bool` (siblings in reverse order at every level, layers and sections unchanged).

- [ ] Tests `setting_needed_twice_changes_nothing_more`, `reversed_turns_siblings_round_but_not_sections_or_layers`; implement; commit.

### Task 5: Bridge: the Docker page

**Files:** Create `src/bridge/docker.rs`; modify `src/bridge/mod.rs`, `snapshot.rs`, `src/bin/maccleanup-gui/glue.rs` only if a command needs it, `gui-web/src/types.ts`.

**Produces:** `PageName::Docker` (`Screen::Docker`); `Snapshot.docker: Option<DockerPageView>` with `status {reading: Option<WorkView>, error, warning, vm, totals}`, `strip: Option<StripView {id, size, in_use, frees_up_to, marked, auto}>` built from the analysis and marks, `tabs: Vec<TabView>`, `tab`, `band: Option<BandView {id, title, count, size, marked, frees}>`, `lines: Vec<DockerLineView {id, depth, kind, name, hits, tags, safety, open: Option<bool>, markable, marked, refused, size: Option<u64>, frees: {kind, bytes}, last_used, proxy, created, share, can_look}>`, `more`, `empty`, `sort`, `reversed`, `filter`, `graph: Vec<GraphGroupView>`, `detail: Option<DockerDetailView {id, lines: Vec<DetailLine {tone, text}>, can_look, needed: Option<bool>}>`. Line id = hash of `DLine::key`.

Commands: `toggle_mark {page:"docker", id}` (band: `mark_docker_bulk` with the keys of the shown lines; item: `toggle_docker_item`; layer: refused with the terminal's notice), `set_fold`, `fold_all` (as `App::docker_fold_all`, moved to `DockerView` so both use it), `set_tab {tab:"images"|"volumes"|"cache"}`, `set_sort {by}` (`SortKey` gains `last_used`, `created`), `set_filter`, `inspect`, `mark_needed {id, marked}`, `rescan` (reload Docker). On `Change::Docker` the bridge rebuilds; the first good read calls the equivalent of `DockerPane::open_first`.

- [ ] Tests in `bridge/docker.rs` with a `FakeRunner` over the fixtures: `tabs_list_what_docker_view_lists`, `unknown_and_other_page_ids_are_refused`, `an_id_survives_a_reload_and_a_gone_one_is_refused`, `a_band_marks_only_the_bulk_safe_and_volumes_refuse`, `the_strip_stays_under_any_filter`, `the_trim_comes_along_and_a_no_is_kept`, `mark_needed_twice_is_one_mark`, `docker_not_running_gives_the_reason_and_no_lines`, `names_are_cleaned`.
- [ ] Implement, `cargo test --features gui`, clippy both ways, commit.

### Task 6: Bridge: look inside

**Files:** Modify `src/bridge/docker.rs`, `mod.rs`, `gui-web/src/types.ts`.

**Produces:** `Snapshot.browse: Option<BrowseView {label, crumbs: Vec<{id,name}>, loading, error, entries: Vec<{id,name,hits,is_dir,size,mtime,share}>, total, items, sort, reversed, filter, empty}>` (while it is set `docker` is `None`). Commands `look_inside {id}` (`Session::open_browse`), `browse_to {id}` (folder entry or crumb; builds the path with `BrowseState::child_dir` / the crumb's own folder, `list_dir`), `browse_back` (drop `dock.browse`, no re-read). `set_sort`, `set_filter` apply to the browser while open. The bridge tick calls `Session::poll_browse`. `show {page}` closes the browser.

- [ ] Tests: `look_inside_lists_a_volume`, `a_container_cannot_be_looked_into`, `a_folder_id_goes_in_and_a_crumb_goes_back`, `a_stale_or_repeated_id_is_refused_while_loading`, `back_returns_without_reading_docker_again` (`dock.job.spawned` unchanged), `an_image_without_a_shell_says_why`, `file_names_are_cleaned`.
- [ ] Implement, test, clippy, commit.

### Task 7: Bridge: tray, blockers, finish

**Files:** Modify `src/bridge/{mod,snapshot,dialogs}.rs`, `gui-web/src/{types.ts,Tray.svelte,Dialog.svelte}`, `transport.fake.ts`, `gui-web/tests/dialogs.spec.ts`.

**Produces:** `TrayView {docker_frees: Option<u64>, docker: usize, trim: bool}` (never added into `frees`); `Confirm` on a review with `problems` returns `Refused(problems[0])` and no `AskNative`; the page disables confirm buttons while `problems` is not empty; `DialogBody::Finish.vm_disk: Option<(u64,u64)>` shown as "Docker.raw on this Mac: X before, Y after".

From the mockup (`docker.html`): the tray's mixed case (`#mixed`) and its wrap rule; Last used and Created read as `fmt::ago` writes them, with `~` when worked out, so the bridge sends them as text; inspector sizes come from Rust (`human_size`, "910.0 MB") and columns from TS `humanSize` ("910 MB"), so make the page show one figure one way.

Also: `DialogBody::Review` gains `docker: Option<{frees, items}>` shown in the recap, and the blocker lines reach the page without "(m marks them)" (the session returns the names, each front end words the line).

- [ ] Tests: `a_docker_only_review_says_what_it_frees_inside_docker`, `a_review_with_a_blocker_asks_nothing`, `docker_marks_show_their_own_figure_in_the_tray`, `finish_carries_the_vm_disk`; Playwright for the disabled button and the finish line. Implement, commit.

### Task 8: The Docker page in Svelte

**Files:** Create `gui-web/src/Docker.svelte`, `DockerInspector.svelte`, `gui-web/tests/docker.spec.ts`; modify `App.svelte` (sidebar entry), `app.css`, `transport.fake.ts`, `format.ts`.

Markup and behaviour as approved in the mockups; reuses `Marked`, `Tray`, `GroupMap`, `Warnings`, the per-page scroll/selection memory and the 500 ms click wait of `List.svelte`. Keys: `Space` marks, `i` details, `Enter` looks inside an image or volume else folds, `ArrowRight`/`ArrowLeft` unfold/fold.

- [ ] Playwright: each tab, marking, band, strip, inspector, graph click, filter, sort header, look inside by name, chevron and double click. Implement, `pnpm check && pnpm test && pnpm format`, commit.

### Task 9: The browser in Svelte

**Files:** Create `gui-web/src/Browse.svelte`; modify `App.svelte`, `transport.fake.ts`, `docker.spec.ts`.

Reuses `Treemap` (rows given safety `caution`, no kids) or bars, and `navigate.ts` for the folder motion (off with reduced motion or `--no-animation`).

- [ ] Playwright: open folder, breadcrumbs, Up, Back keeps the Docker tab and selection, filter, error state, no checkboxes or tray. Implement, test, commit.

### Task 10: Docs, dist and the real window

- [ ] `CLAUDE.md` (GUI paragraph, code map), roadmap (3b status), `docs/features.md`, `known-limits.md`, `development.md`, `CHANGELOG.md`.
- [ ] `cd gui-web && pnpm build && pnpm format:check`; `cargo test`, clippy with and without `--features gui`, `smoke_pty.py`; commit with `dist/`.
- [ ] By hand with Docker Desktop: the page, look into a volume and an image, the native question for a removal (answer No).
