# GUI Phase 3a: List Pages Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Caches & Projects, Runtimes, Uninstall and Leftovers in `maccleanup-gui`, after closing the native-confirmation hole, and without the web view's "Reload" menu.

**Architecture:** `Targets::lines` stays the only listing; `src/bridge/lists.rs` turns it into a `ListView` and resolves opaque line ids back to `LineKey`s; `gui-web/src/List.svelte` draws it. Logic the terminal drawing code holds today (section titles, weights, group safety, highlight positions, empty reasons) moves where both front ends can call it.

**Tech Stack:** Rust 2024, Tauri 2, Svelte 5, TypeScript, Playwright, pnpm.

**Spec:** `docs/superpowers/specs/2026-12-02-gui-phase3a-list-pages-design.md` (read it and `CLAUDE.md` first).

## Global Constraints

- The page names things only by ids from the last snapshot; it never sends a path, command or `LineKey`; no `{@html}`; every string from the session goes through `clean_name`/`clean_text`.
- No listing, filter, sort or marking rule in TypeScript.
- `src/session/` stays UI-free (`tests/session_is_ui_free.rs`).
- The `command` handler stays `#[tauri::command(async)]`; nothing slow on the UI thread.
- The terminal app behaves as before, except the figures Task 3 changes (section figures, and totals and review figures for marked folders outside the scan). `tests/render.rs` and `scripts/smoke_pty.py` keep passing.
- Real tool commands never run in tests: `FakeRunner`; app lookups use `Session::set_app_roots` on a sandbox.
- `src/bridge/*` and `gui-web/src/types.ts` change together.
- No "Mark all" button of any kind.
- Dependencies only with `cargo add` / `pnpm add` (none is expected).
- **Checks before every commit** (called "the checks" below):
  `cargo fmt`; `cargo clippy --all-targets -- -D warnings`; `cargo clippy --all-targets --features gui -- -D warnings`; `cargo test --features gui`; and when `gui-web/` changed, in `gui-web`: `pnpm format && pnpm check && pnpm test && pnpm build` (commit the rebuilt `gui-web/dist`).
- Commits need no extra consent in this repository. Add only the task's files. Every user-visible change adds a line under **Unreleased** in `CHANGELOG.md` in the same commit.

## Review Focus

1. A click while the scan rebuilds and reorders the list: acts on the line clicked or is refused, never on another one (Task 4).
2. Two installed copies of one app (same title) and one folder listed in two groups: distinct ids; a mark shows in every listing (Task 4).
3. The inspected line disappears (cleaned, filtered away, page changed): no details, no panic (Task 6).
4. Control or text-direction characters in a group title, command or program path, on the page and in the native question: cleaned (Tasks 1 and 4).
5. A Mac with no apps, Spotlight off, or tools still being looked up: the page says why the list is empty, never a blank page (Tasks 5 and 8).

---

### Task 1: The native question shows what will run

**Files:**
- Modify: `src/bridge/mod.rs` (`NativePrompt`, `native_prompt`, `confirm_after_native`, tests)
- Modify: `src/bridge/dialogs.rs` (`CommandView`)
- Modify: `src/bin/maccleanup-gui/glue.rs` (call site, tests)
- Modify: `gui-web/src/types.ts`, `gui-web/src/Dialog.svelte`, `gui-web/tests/app.ts` (`command()` gains `program`), `gui-web/tests/dialogs.spec.ts`

**Interfaces:**
- Produces: `NativePrompt { dialog: u64, title: String, body: String, runs: String }`; `Bridge::confirm_after_native(&mut self, asked: &NativePrompt) -> Result<(), CommandError>`; `const PROMPT_COMMANDS: usize = 20`; `CommandView.program: String` (TS `program: string`).

`runs` is the fingerprint of what the yes will do: for reviews (and irreversible) every item path plus program and arguments of every `ReviewCommand::effective_spec()` and every `group` spec; for delete-forever the held id (or "all" plus count); for the quit warning empty. No size or space figure goes into it.

Prompt body, in this order: today's first sentence; the paths (`listing`); the command lines. One line per command that will run, forced ones first: `"[--force] " (only when forced) + display line + "  via " + program`. At most `PROMPT_COMMANDS`, then `and N more (M of them forced)`. Titles: with commands `Run these commands?`; a review without commands that needs the password `Move with your password?`, body without any "command(s)" wording. The irreversible body lists the commands too.

- [ ] **Step 1: Write failing tests** in `src/bridge/mod.rs` tests, building a `Dialog::Review` with `ReviewCommand`s directly through the session (copy how `native_prompt` tests set up reviews; add a helper `command_review(b, vec![spec...])`). The commands that get forced need `can_force: true` and non-empty `force_args`, or `ToggleForce` does nothing. The helper `ask` sends `CommandsShown` **before** `Confirm` (`Confirm` returns `AskNative` without checking it, and the later yes would then be refused by that gate instead of the fingerprint):

```rust
#[test]
fn the_question_names_each_command_and_its_program() {
    // two specs: "/a/bin/pnpm" and "/b/bin/pnpm", both `store prune`
    assert!(p.body.contains("pnpm store prune  via /a/bin/pnpm"), "{}", p.body);
    assert!(p.body.contains("pnpm store prune  via /b/bin/pnpm"));
}
#[test]
fn forced_commands_come_first_and_a_cut_list_counts_them() {
    // 25 commands, numbers 22..25 forced
    assert!(p.body.lines().find(|l| l.contains(" via ")).unwrap().starts_with("[--force] "));
    // 25 commands, all forced
    assert!(p.body.contains("and 5 more (5 of them forced)"));
}
#[test]
fn a_yes_is_refused_when_force_changed_while_it_was_asked() {
    let p = ask(&mut b);                       // handle(Confirm) -> AskNative
    b.handle(Command::ToggleForce).unwrap();
    b.handle(Command::CommandsShown { dialog: p.dialog }).unwrap(); // without this today's code already refuses
    assert!(matches!(b.confirm_after_native(&p), Err(CommandError::Refused(_))));
    assert!(b.session.cmd_job.is_none() && b.session.job.is_none());
}
#[test]
fn an_unchanged_question_confirms_even_after_figures_fill_in() { /* snapshot() between ask and yes; Ok(()) */ }
#[test]
fn a_password_only_review_is_not_called_a_command_review() {
    assert_eq!(p.title, "Move with your password?");
    assert!(!p.body.contains("command"), "{}", p.body);
}
#[test]
fn bidi_in_a_program_path_is_cleaned_in_the_question() { assert!(!p.body.contains('\u{202e}')); }
```

- [ ] **Step 2:** `cargo test bridge::` — expect compile failure on `confirm_after_native(&p)`.
- [ ] **Step 3: Implement** as described. `confirm_after_native` rebuilds `native_prompt(id)` and refuses with `"what would run changed; look at it again"` unless `runs` is equal. Update `glue.rs` (`confirm_after_native(&prompt)`) and existing callers.
- [ ] **Step 4:** `cargo test --features gui` passes.
- [ ] **Step 5: Page.** Failing Playwright tests in `dialogs.spec.ts`: a command in the review shows `via /opt/pnpm`; a finish dialog with `moved: 0, emptied: 0` and two command outcomes (one `ok: false`) has heading `Commands finished`, text `1 of 2 succeeded`, and no `To Be Deleted` wording. Implement in `Dialog.svelte`.
- [ ] **Step 6:** The checks; commit `fix(gui): the native question shows the commands it approves`.

### Task 2: No "Reload" menu

**Files:** Create `gui-web/src/contextmenu.ts`; modify `gui-web/src/main.ts`; test `gui-web/tests/explorer.spec.ts`.

**Interfaces:** Produces `blockPageMenu(): void` (called once in `main.ts`).

- [ ] **Step 1: Failing test:**

```ts
const cancelled = (page: Page, selector: string) =>
  page.locator(selector).first().evaluate((el) => {
    const e = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    el.dispatchEvent(e);
    return e.defaultPrevented;
  });
test("the web view's menu is cancelled except in text fields", async ({ page }) => {
  await page.goto("/");
  expect(await cancelled(page, ".side")).toBe(true);
  expect(await cancelled(page, ".table .row .name")).toBe(true);
  expect(await cancelled(page, "input[type=search]")).toBe(false);
});
```

- [ ] **Step 2:** `pnpm test` fails on `.side`.
- [ ] **Step 3:** A `document` `contextmenu` listener that calls `preventDefault()` unless the target is a `textarea` or a text-like `input` (`text`, `search`; a checkbox is not).
- [ ] **Step 4:** The checks; commit `fix(gui): no web view menu with Reload`.
- [ ] **Step 5 (by hand, owner at Task 7):** in the real window "Reload" appears nowhere, the filter box included. If the filter box still offers it, remove the exception (Copy and Paste stay in the Edit menu), change the test's last line to `true`, and say so.

### Task 3: One "marks free" figure per section

**Files:** Modify `src/session/types.rs` (`JointSpace`), `src/session/marks.rs` (`joint_inputs`, `joint_of`, `section_frees`, tests).

**Interfaces:** `JointSpace` replaces `projects` and `tools` with `sections: [Space; SectionKind::ALL.len()]` (indexed by position in `SectionKind::ALL`). `Session::section_frees(&self, SectionKind) -> Option<u64>` keeps its signature (`ui/targets.rs` unchanged).

A section's set is: every marked path that equals or lies inside one of its rows, plus every row of the section that lies inside a marked folder (the row, not the folder above). Keep only the outermost. A section with no marks is zero without calling `space_of_set` (a mark must not cost 15 passes over the clone tables). A path in the scan tree counts as its node; one outside it counts with its row's usage.

Bug to fix on the way (found while planning): `joint_of` measures a marked folder outside the scan with `file_space`, which for a directory returns only the directory entry, so apps in `/Applications` add almost nothing to the totals. A directory outside the scan must count as its `Usage::disk`. This also raises the terminal app's total and the review's "free after cleaning" when such folders are marked: the CHANGELOG line (Fixed) says so.

- [ ] **Step 1: Failing tests** in `marks.rs` tests (use `session`, `folder_row`, `group`; set `group.section`; wait for `set_space` as neighbouring tests do):

```rust
#[test]
fn each_section_counts_only_its_own_marks() {
    // sections NodeVersions (folder a, 8192) and UvTools (folder b, 4096), both marked
    assert_eq!(s.section_frees(SectionKind::NodeVersions), Some(a_disk));
    assert_eq!(s.section_frees(SectionKind::UvTools), Some(b_disk));
    assert_eq!(s.section_frees(SectionKind::Projects), Some(0));
}
#[test]
fn a_marked_parent_counts_only_the_rows_under_it() { /* mark `x`, rows `x/a` in one section: Some(disk of x/a) */ }
#[test]
fn a_marked_folder_outside_the_scan_counts_its_row_size() {
    // an Apps row for a real directory outside the sandbox home, row disk 1_000_000
    assert_eq!(s.section_frees(SectionKind::Apps), Some(1_000_000));
    assert!(s.joint_frees().unwrap() >= 1_000_000);
}
```

- [ ] **Step 2:** `cargo test each_section` fails.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** The checks; commit `fix: each list section shows what its own marks free`.

### Task 4: Bridge: the list view, marking, folds, filter and sort

**Files:**
- Create: `src/bridge/lists.rs` (view types, building them, line ids, its commands' bodies, tests)
- Modify: `src/bridge/mod.rs` (`PageName`, `Command`, `Show`, `SetSort`, `ToggleMark`, `snapshot`), `src/bridge/snapshot.rs` (`Snapshot.list`, `TrayView.up_to: u64`)
- Modify: `src/targets.rs` (`LineKey: Hash`; moved helpers), `src/ui/targets.rs` (use them)
- Modify: `gui-web/src/types.ts`, `gui-web/src/transport.fake.ts` (`list: null`, `up_to: 0`)

**Interfaces:**
- `PageName`: `Explorer, Tobedeleted, Caches, Runtimes, Uninstall, Leftovers`; screen strings `caches`, `runtimes`, `uninstall`, `leftovers`; `Show` calls `Session::show` with `Screen::Targets/Runtimes/Uninstall/Leftovers` and clears the filter.
- New commands: `SetFold { id: String, open: bool }`, `FoldAll { open: bool }`.
- `Snapshot.list: Option<ListView>`; on a list page `explorer.rows` is empty and the folder is not listed.
- `pub const LINE_CAP: usize = 5000;`
- Moved into `src/targets.rs`: `SectionKind::title(self) -> &'static str` (the terminal's words without the leading space), `SectionKind::key(self) -> &'static str` (snake case), `weight(sort: SortBy, r: &Row) -> u64`, `Group::safety(&self) -> Safety`, `Group::title_hits(&self, q: &Query) -> Vec<usize>` (char positions in `title`).
- `Session::group_marked(&self, g: &Group) -> bool` (the graph's rule in `ui::targets::graph_data`).

```rust
pub struct ListView {
    pub sort: &'static str, pub reversed: bool, pub filter: String,
    pub items: usize, pub size: u64, pub disk: u64,   // everything on this page
    pub shown: usize,                                 // item rows in `lines`
    pub lines: Vec<LineView>, pub more: usize,        // beyond LINE_CAP
}
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LineView {
    Section { id: String, section: &'static str, title: &'static str, disk: u64,
              marked: usize, frees: Option<u64>, waiting: bool },
    Group { id: String, title: String, subtitle: String, hits: Vec<usize>, open: bool,
            items: usize, marked: usize, size: u64, disk: u64, frees: Option<u64>,
            mtime: i64, apple: bool, running: bool },
    Row { id: String, name: String, hits: Vec<usize>, safety: &'static str,
          is_dir: bool, command: Option<String>, regen: String, mark: MarkView,
          locked: Option<&'static str>,            // "running" | "apple"
          kept: bool, queued: bool, scanning: Option<u64>,
          size: u64, disk: u64, frees: Option<u64>, mtime: i64, share: f64 },
}
```

Rules: values are what `ui/targets.rs` draws (`section_line`, `group_line`, `row_line`; rows use `Row::live()`; `waiting` as its Apps/Leftovers remark; `locked` is `"running"` when the group runs, else `"apple"`; `share` is `weight` over the group's rows). A line id is a hash of its `LineKey` (same line, same id across rebuilds); the bridge keeps `HashMap<String, LineKey>` of the lines last sent, and an id not in it is `CommandError::UnknownRow`. `ToggleMark { page, id }` must name the page shown, then calls `session.toggle_target(&key, page)`; a refusal is the session's notice, not an error. `SetSort` also sets `session.list_sort` and re-sorts `session.targets`; reversed reorders group blocks within a section and rows within a group, never sections.

- [ ] **Step 1: Failing tests** in `lists.rs`. Helper:

```rust
fn caches() -> (TempDir, PathBuf, Bridge) {
    let (d, home, mut s) = session(&["proj/package.json", "proj/node_modules/x/a.js",
                                     "web/package.json", "web/node_modules/y/b.js"]);
    s.runner = Arc::new(FakeRunner::new(&[]));
    let mut b = Bridge::new(s);
    b.handle(Command::Show { page: PageName::Caches }).unwrap();
    settle(&mut b); // snapshot until !tools_looking() && !targets_building()
    (d, home, b)
}
```

Tests (assert on the serialised snapshot or the view):
`the_caches_lines_are_the_sessions_lines` (same count and order as `session.targets.lines(&empty, Page::Caches)`);
`only_the_page_shown_is_sent` (`list` is `Some`, `explorer.rows` empty; after `Show Explorer`, `list` is `None`);
`a_line_id_survives_a_rebuild_and_a_resort` (id taken, `session.rebuild_targets()`, `SetSort{Name}`, settle, `ToggleMark` marks the same path);
`an_unknown_or_other_page_id_is_refused` (`"x"`, a Caches id after `Show Runtimes` → `UnknownRow`; `ToggleMark{page:"explorer"}` on Caches → `WrongPage`; no marks);
`marking_a_row_a_group_and_a_section` (`session.marks` as `toggle_target` leaves it);
`folding_says_the_state_wanted` (`SetFold{open:false}` twice keeps it folded; rows gone; `FoldAll{open:true}` brings them back);
`the_filter_runs_here_highlights_and_clears_on_another_page`;
`reversing_keeps_sections_in_place` (pure test of the reorder function on a hand-written `Vec<Line>` with two sections);
`copies_with_one_title_and_a_folder_in_two_groups_get_their_own_ids` (hand-made `session.targets.groups`; mark one listing, both rows report `marked`);
`odd_titles_are_cleaned` (a group titled with `\u{202e}` and `\n`).

- [ ] **Step 2:** `cargo test bridge::lists` fails to compile.
- [ ] **Step 3:** Move the helpers (the terminal tests must stay green), then implement the view and commands.
- [ ] **Step 4:** Mirror the types in `types.ts`.
- [ ] **Step 5:** The checks; also `cargo build && python3 -I scripts/smoke_pty.py target/debug/maccleanup`. Commit `feat(gui): the bridge lists the four cleanup pages`.

### Task 5: Bridge: status, empty reasons, Full Disk Access and Rescan

**Files:** Modify `src/session/lists.rs` (empty reason), `src/ui/targets.rs` (use it), `src/bridge/{mod,lists,snapshot}.rs`, `src/bin/maccleanup-gui/main.rs`, `gui-web/src/types.ts`, `transport.fake.ts`, `App.svelte`/`Explorer.svelte` (warning and Rescan button), `gui-web/tests/explorer.spec.ts`.

**Interfaces:**
- `pub enum ListEmpty { Busy { apps: bool }, NoMatch, Looking, Nothing(String) /* Leftovers note */, NothingFound, NothingToClean, Scanning }` and `Session::list_empty(&self, page: Page, filtering: bool) -> ListEmpty`, same order of tests as `ui::targets::render_list`.
- `ListView.empty: Option<String>` (the terminal's sentences with `…`; `Busy` is `Looking at your installed apps` / `Building the list`).
- `Snapshot.status: StatusView { scanning: bool, files: u64, tools: Option<WorkView>, apps: Option<WorkView>, building: Option<WorkView>, fda_missing: bool, root_note: Option<String> }`, `WorkView { phase: String, done: usize, total: usize }`.
- `Bridge::set_fda_missing(&mut self, bool)`; `main.rs` passes `maccleanup::perms::full_disk_access_missing(&paths.home)`.
- `Command::Rescan { all: bool }`: while scanning, notice `A scan is still running. Wait for it to finish.`; everything when `all`, on a list page, or at the scan root (`session.rescan_everything()`, stack back to the root); else the folder shown (`session.scanner.rescan_dir`, as `App::rescan`).

- [ ] **Step 1: Failing tests:** `an_empty_list_says_why` (a filter matching nothing → `(nothing matches the filter)`; before settle → non-empty reason); `leftovers_without_spotlight_say_so` (set `targets.leftovers_note`); `rescan_picks_up_a_new_file` (write a file, `Rescan{all:false}`, wait idle, it is listed); `rescan_while_scanning_only_says_so`; `the_disk_access_warning_reaches_the_page`. Playwright: with `status.fda_missing` the text `Full Disk Access is missing` shows; the `Rescan` button sends `{type:"rescan", all:false}`; the Explorer also has `Rescan all` sending `all:true`.
- [ ] **Step 2:** Run them; they fail.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** The checks and the smoke script; commit `feat(gui): rescan, disk access warning and list status`.

### Task 6: Bridge: details, related folders, Show in Explorer

**Files:** Modify `src/bridge/{lists,mod,snapshot}.rs`, `src/scan.rs` (or a module both can use) and `src/app.rs` (share `stack_to`), `gui-web/src/types.ts`.

**Interfaces:**
- `pub fn chain_to(root: &Arc<Node>, dir: &Path) -> Option<Vec<Arc<Node>>>` in `src/scan.rs`; `App::stack_to` calls it.
- Commands: `Inspect { id: Option<String> }`, `MarkRelated { id: String }` (Caches only, else `WrongPage`), `ShowInExplorer { id: String }` (notice `That folder is not in the scan` when `chain_to` fails).
- `ListView.detail: Option<DetailView>`:

```rust
pub struct DetailView {
    pub id: String, pub name: String, pub path: String, pub safety: &'static str,
    pub regen: String, pub note: Option<String>,
    pub command: Option<String>, pub program: Option<String>,
    pub mark: MarkView, pub locked: Option<String>,        // the session's reason
    pub space: SpaceViewOut,
    pub set_frees: Option<u64>, pub any_marked: bool,
    pub holders: Vec<HolderView /* path, disk, mark */>, pub can_relate: bool,
}
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SpaceViewOut {
    Measured { frees_now: u64, snapshots: u64, shared_outside: u64, shared_inside: u64, saved: u64 },
    Outside { disk: u64 },
    Scanning { files: u64 },
}
```
- `ExplorerView.focus: Option<Focus { key: String, seq: u64 }>`: the row `ShowInExplorer` asked to select, sent until the next folder change; `seq` grows with each request.

The inspected `LineKey` is bridge state; each snapshot resolves it against the current list, calls `session.request_holders`, and sends nothing if it is gone or not a row. `Show` clears it.

- [ ] **Step 1: Failing tests:** `inspecting_a_row_gives_its_details`; `details_vanish_with_the_line` (remove the group from `session.targets`, then filter it away, then change page: `detail` is `None` each time); `holders_arrive_and_mark_related_marks_them` (a cloned folder pair with `testutil::clone_file`); `mark_related_is_only_for_caches`; `show_in_explorer_opens_the_parent_and_names_the_row` (`screen == "explorer"`, `explorer.focus` equals that row's `key`).
- [ ] **Step 2–3:** See them fail; implement.
- [ ] **Step 4:** The checks and the smoke script; commit `feat(gui): list details, related folders and show in explorer`.

### Task 7: The Caches & Projects page, then stop for the owner

**Files:** Create `gui-web/src/List.svelte`, `gui-web/src/ListInspector.svelte`, `gui-web/src/GroupMap.svelte` (or reuse `Treemap.svelte` through a shared tile shape), `gui-web/tests/lists.spec.ts`; modify `App.svelte` (enable only Caches & Projects), `Explorer.svelte` (apply `explorer.focus` to its selection once per `seq`, so the user can change it while snapshots keep coming, and after the path-change effect that clears the selection; move the tray into `Tray.svelte` used by both), `app.css`, `types.ts`, `tests/app.ts` (`listView(patch)` sample with one section, one open and one folded group, a folder row, a command row, a kept row). Add to `ListView`: `pub graph: Vec<GraphGroupView { id, label, size, disk, frees, safety, marked: bool, selected: bool }>` (groups in `lines`, labels, `Group::safety`, `Session::group_marked`), with a bridge test `the_graph_is_the_groups_shown`.

Look: the cards of `gui-web/mockups/` (`?` `#caches`, `renderCaches` in `mock.js`): each group a card, each item with `regen` under its name and `Runs <command>`; above them a header row with sortable Name, Size, On disk, Frees, Modified; graph (treemap or bars, no nesting, no motion) above; inspector on the right; no "Mark all" button. `hits` count Rust `chars()`: index with `Array.from(text)`, and draw the highlights as ordinary elements.

This task is done in two commits, each reviewable: **7a** table, marking, folds, filter, sort, status and totals; **7b** graph, inspector, shared tray and focus.

- [ ] **Step 1: Failing Playwright tests** (`lists.spec.ts`), each asserting the sent command:
  - a row's checkbox sends `{type:"toggle_mark", page:"caches", id}`; so do a group's and a section's; a locked row's box is disabled;
  - the fold button sends `{type:"set_fold", id, open:false}`; `Fold all` / `Unfold all` send `fold_all`;
  - typing in Filter sends `set_filter` once after the pause; `hits` are wrapped in `<mark>`;
  - the `On disk` header sends `set_sort` and carries `aria-sort`;
  - clicking a row sends `inspect`; with a `detail` the inspector shows `comes back:`, holders, and `Mark related`, which sends `mark_related`; `Show in Explorer` sends it;
  - clicking a graph tile selects the group header; hovering a header lights its tile;
  - a selected section header's inspector reads `Marking this marks every folder in this section`, a group header's `Marking this marks every folder here`;
  - a title with an emoji before the match wraps the right letters in `<mark>`;
  - a command row with `frees: 1000` reads `≤1.0 KB`, `queued` rows read `queued`, a kept row says `kept`;
  - the totals line shows `items`, `size` and `disk`; with a filter it also reads `1 shown of 3`;
  - `empty` text is shown when set; `more > 0` shows `N more not shown`;
  - the tray shows `up to … by tool commands` when `up_to > 0`;
  - no button named `/mark all/i` exists.
- [ ] **Step 2:** `pnpm test` fails.
- [ ] **Step 3:** Implement. Keyboard as the Explorer: arrows move, space marks, Enter opens/folds, `i` inspects.
- [ ] **Step 4:** The checks after each half; commit `feat(gui): the Caches & Projects list`, then `feat(gui): Caches & Projects graph and details`.
- [ ] **Step 5: Check the real window** (`cargo run --release --features gui --bin maccleanup-gui`): list fills while scanning; no stutter with many groups open (if it stutters, window the list and say so); "Reload" gone (Task 2, step 5); mark a command row, review, `Use --force` if offered, read the native question, **answer Cancel**.
- [ ] **Step 6: STOP. Show the owner the page and wait for approval before Task 8.**

### Task 8: Runtimes, Uninstall and Leftovers

**Files:** Modify `gui-web/src/App.svelte`, `List.svelte`, `gui-web/tests/lists.spec.ts`, `src/bridge/lists.rs` (tests).

- [ ] **Step 1: Failing tests.** Bridge: `uninstall_lists_sandbox_apps` (`set_app_roots` on a sandbox with one fake `.app`; group listed, header marks its home folders); `a_marked_node_version_refuses_its_packages_with_a_notice` (hand-made targets); `a_running_app_cannot_be_marked`. Playwright: on `uninstall` the last column header is `Opened` and `mtime: 0` reads `never`; `apple` and `running` groups show `Apple's own` / `running` and are dimmed; `Mark related` is absent off Caches; each of the three sidebar entries sends `show`.
- [ ] **Step 2–3:** See them fail; implement.
- [ ] **Step 4:** The checks; commit `feat(gui): Runtimes, Uninstall and Leftovers`.
- [ ] **Step 5:** Check each page once in the real window; on Uninstall open a review that needs the password, read the question, answer Cancel.

### Task 9: Documentation

**Files:** `CLAUDE.md` (GUI paragraph: pages built, `bridge/lists.rs`, the `runs` fingerprint under the trust boundary), `docs/superpowers/plans/2026-12-01-gui-roadmap.md` (phase 3 split 3a–3d, 3a status), the spec's Status line, `docs/features.md`, `docs/known-limits.md` (20-line cap in the native question; moves-only reviews without a password have no native question; `LINE_CAP`; anything left unchecked by hand), `docs/development.md`, `README.md` if it lists GUI pages, `CHANGELOG.md`.

- [ ] **Step 1:** Update them to what was built.
- [ ] **Step 2:** The checks and the smoke script; commit `docs: GUI phase 3a`.
