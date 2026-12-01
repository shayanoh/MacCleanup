# GUI Phase 1 (UI-free session core) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Move everything that is true whichever front end looks out of `App` into a UI-free `Session`, put the safety rules inside it, and fix the shared `ToBeDeleted` list, with the TUI behaving as before.

**Architecture:** `App { session: Session, <view state> }`, with `impl Deref/DerefMut<Target = Session> for App` so that `app.marks`, `app.dialog` and the existing tests keep working. Safety gates are added first, in place, then code moves page by page. `App::update(Tick)` calls `Session::poll()` and repairs the view from the changes it returns.

**Tech Stack:** Rust 2024, MSRV 1.95, ratatui 0.30 (TUI only), `std::fs::File::lock`.

**Spec:** `docs/superpowers/specs/2026-12-01-gui-design.md` (sections 6, 8, 10, 12)

## Global Constraints

- `src/session/` uses no `ratatui`, `tauri`, `crate::ui`, `crate::input`, `crate::glyphs`, `crate::anim` or `crate::app`.
- The TUI behaves as before. The only intended change is that `y` is refused while a dialog's content is not drawn yet (grow-in).
- No new dependencies in this phase.
- All `CLAUDE.md` safety, accounting and responsiveness rules stay; nothing slow moves onto the calling thread of `poll()`.
- Moving code keeps its comments, validation and error handling. A moved function is moved, not rewritten.
- After **every** task: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo build && python3 -I scripts/smoke_pty.py target/debug/maccleanup` all pass. This is "the gate" below.
- Tests use sandboxes and `FakeRunner`; no real tool command runs; the binary only runs with a throwaway `HOME`.
- `CHANGELOG.md` gets a line only for user-visible changes (Tasks 1 and 2). `CLAUDE.md` changes in the commit that makes it wrong.
- Work on `main` or a short branch merged to `main`; this phase is releasable at every commit.

## Decisions made by this plan (rulings against the spec's wording)

- `Screen`, `SortBy`, `Dialog` and related plain types move to `session` and are re-exported from `app`.
- List sort and folds stay inside `Targets` in the session, set by the front end (`Targets::build` needs them). One front end uses a session at a time.
- Existing `app.rs` tests stay where they are as TUI integration tests; new session tests cover the gates without `App`.
- `session.tick` (one per `poll`, called every 50 ms) belongs to the session: snapshot settling and elapsed times need it.

## Review Focus

- A second process removes or restores a held item that this one still shows: acting on it gives an error message, never a panic and never a wrong item.
- A confirm that arrives late (a double click, a queued key) after the dialog was replaced: nothing runs.
- A terminal resized so that a command list no longer fits, before it was ever drawn whole: `y` stays refused until the end has been shown.
- The folder the Explorer is showing disappears during a cleanup: the view moves to the parent, as today.
- The lock file cannot be created or locked (read-only holding folder, a volume without locks): the move is refused with an error and nothing is moved.

---

### Task 1: One `ToBeDeleted` list, safe between processes

**Files:**
- Modify: `src/softdelete.rs`, `CHANGELOG.md` (Fixed), `docs/safety.md`

**Interfaces:**
- `new_id()` is `<nanos>-<counter>` and the counter starts at 0 in every process, so two processes can make the same id (the move is then refused by `create_dir`). It becomes `<nanos>-<pid>-<counter>` (`item_dir` already accepts digits and dashes; old ids stay valid). Test `new_ids_carry_the_process_id`: the second dash-separated part of `new_id()` equals `std::process::id()`.
- Produces: `Holding`'s public API is unchanged. `guard()` becomes `fn guard(&self) -> io::Result<ManifestGuard<'_>>`, holding the in-process mutex and an exclusive `File::lock` on `<holding>/manifest.lock`, both released on drop.

- [ ] **Step 1:** Write the failing test:

```rust
#[test]
fn two_holdings_on_one_folder_lose_no_entries() {
    // Two `Holding`s have separate mutexes, like two processes.
    let s = sandbox();
    let other = Holding::open(s.holding.dir().to_path_buf()).unwrap();
    let files: Vec<PathBuf> = (0..200).map(|i| s.home.join(format!("f{i}"))).collect();
    files.iter().for_each(|f| write(f, "x"));
    std::thread::scope(|scope| {
        for (holding, half) in [(&s.holding, &files[..100]), (&other, &files[100..])] {
            let policy = &s.policy;
            scope.spawn(move || {
                for f in half {
                    holding.move_in(policy, f, Usage::default()).unwrap();
                }
            });
        }
    });
    assert_eq!(s.holding.list().unwrap().len(), 200);
}
```

(use the real `move_in` signature) plus `unwritable_lock_file_refuses_the_move`: make `manifest.lock` a directory; `move_in` returns `Err(HoldError::Io(_))` and the file is still in place.

- [ ] **Step 2:** `cargo test two_holdings_on_one_folder` — expected FAIL (an `unwrap` on a manifest error, or fewer than 200 entries). If it passes, raise the count until it fails; do not continue without a failure.
- [ ] **Step 3:** Implement. Every manifest read-modify-write is under one `guard()`, including `open`'s "create if missing". The lock is never held while files are removed (existing rule). `delete_forever_with` on an id another process already removed returns `NotFound`.
- [ ] **Step 4:** Add test `acting_on_an_item_the_other_holding_deleted_is_an_error` (delete through `other`, then `restore` and `delete_forever` through `s.holding` return `Err(HoldError::NotFound(_))`).
- [ ] **Step 5:** The gate; commit `fix: lock the ToBeDeleted list between processes`.

### Task 2: Safety gates that fail closed (still in `App`)

**Files:**
- Modify: `src/app.rs`, `src/input.rs`, `src/ui/mod.rs`, `src/ui/dialogs.rs`, `src/testutil.rs`, `CHANGELOG.md` (Changed), `CLAUDE.md` (UI conventions: the review rule), `docs/safety.md`

**Interfaces:**
- Produces:
  - `pub enum Consent { DefaultKey, Explicit }`
  - `pub struct DialogId(u64)` (`Clone, Copy, PartialEq, Eq, Debug`)
  - `App.dialog_id: DialogId`; `fn open_dialog(&mut self, d: Dialog) -> DialogId` is the only way a **new** dialog is shown (putting a taken dialog back keeps its id)
  - `pub fn confirm(&mut self, id: DialogId, consent: Consent) -> bool` (`false` = refused, nothing ran)
  - `pub fn report_commands_shown(&mut self, id: DialogId)`
  - `Action::Confirm` means `Explicit`; new `Action::ConfirmDefault` means `DefaultKey` (Enter)

Rules: `DefaultKey` is refused for a review with `needs_y()`, for `Irreversible`, `ConfirmForever` and `QuitWarning`. A review with commands is refused until `report_commands_shown` was called with its id; a new review starts as not shown. A wrong id is refused. `layout.review_rows == 0` no longer counts as shown.

- [ ] **Step 1:** Write failing tests in `app.rs`, one per rule, each asserting that the dialog is still open and that `FakeRunner` ran nothing: `default_key_never_confirms_a_review_that_needs_y`, `default_key_never_confirms_irreversible_or_forever`, `default_key_still_confirms_a_plain_review`, `commands_never_shown_cannot_run`, `a_stale_dialog_id_confirms_nothing` (open review, cancel, open again, confirm with the first id).
- [ ] **Step 2:** `cargo test default_key commands_never stale_dialog` — expected: compile failure on the missing items.
- [ ] **Step 3:** Implement. In `input.rs`, change **only the plain `Dialog::Review(_)` arm**, the one place Enter maps to `Confirm`, to `ConfirmDefault`; Enter keeps meaning `Cancel` in the quit warning, finish and notice dialogs. The other existing Enter tests in `input.rs` pass unchanged; only the plain-review expectation becomes `ConfirmDefault`. In the TUI, after a frame in which the dialog's content was drawn (fully grown) and either `body_len <= review_rows` or the scroll is at its end, call `report_commands_shown(dialog_id)`. The existing refusal notice text stays.
- [ ] **Step 4:** `testutil::open_review_ready` reports shown; fix the tests that confirmed reviews with commands without it. Add to `tests/render.rs` `review_with_commands_needs_a_drawn_frame_before_y` (open, `y` refused; draw; `y` runs) and `a_list_that_stops_fitting_before_it_was_drawn_keeps_y_off`.
- [ ] **Step 5:** The gate. `smoke_pty.py` waits for content before `y`; if it fails, fix the script's wait, not the gate. Commit `refactor: confirmation rules live with the dialog, not the key map`.

### Task 3: `session` module with selection and marking

**Files:**
- Create: `src/session/mod.rs` (struct `Session`, plain types), `src/session/marks.rs`, `tests/session_is_ui_free.rs`
- Modify: `src/app.rs`, `src/lib.rs`, `src/targets.rs` (receives `LineKey`), `src/ui/docker.rs` and a new home for `tidy_command` in `src/docker/model.rs`

**Interfaces:**
- Produces: `pub struct Session` with `pub` fields `scanner, policy, holding, runner, accounting, free_now, root: Arc<Node>, tick, notice, should_quit, dialog, dialog_id, marks, tool_marks, targets`; `App { pub session: Session, .. }` with `Deref` and `DerefMut`; `Session::new(scanner, root, policy, holding, accounting) -> Session`, `with_runner`, `with_app_roots`.
- `targets::LineKey` and `Targets::resolve(&self, key: &LineKey, filter: &Query, page: Page) -> Option<Line>`.
- Marking, by identity: `toggle_path(&mut self, path: PathBuf, usage: Usage, name: &str) -> bool`, `toggle_target(&mut self, key: &LineKey, page: Page)`, `mark_state`, `row_mark`, `marked`, `marks_changed`, `mark_related(&mut self, key: &LineKey)`, `request_holders(&mut self, path: &Path)`, `holders_view(&self, path: &Path) -> Vec<Holder>`, `joint_frees`, `section_frees`, `tools_up_to`, `recheck_app_marks`; also `refresh_free` (reads the volume of `root`).

- [ ] **Step 1:** Write `tests/session_is_ui_free.rs`: read every `.rs` under `src/session/`; fail on any of `ratatui`, `tauri`, `crate::ui`, `crate::input`, `crate::glyphs`, `crate::anim`, `crate::app`; fail also if the folder holds no files. Run it — expected FAIL (no folder).
- [ ] **Step 2:** Create the module and move the types, fields and functions named above (they are the `core` and marking `MIXED` functions around `app.rs` lines 1796-2353 at commit `357f0b4`). Cursor lookups stay in `App`, which passes the key.
- [ ] **Step 3:** Add `src/session/marks.rs` tests without `App` (sandbox `Session`): a protected path is refused with a notice; marking a parent replaces child marks; `toggle_target` on a `LineKey` that no longer resolves does nothing.
- [ ] **Step 4:** The gate; commit.

### Task 4: Docker and the file browser

**Files:**
- Create: `src/session/docker.rs`
- Modify: `src/app/dockerpage.rs` (keeps view only), `src/docker/state.rs`, `src/ui/docker.rs`, `src/ui/docker_files.rs`

**Interfaces:**
- Produces: `session.dock: docker::state::DockerData` (`job, work, load, error, analysis, stale, read_once, warning, browse data, trim_auto, trim_declined`); `App.docker: DockerPane` (`view: DockerView, lines, cursor, offset, detail_scroll, detail_max, detail_key`); `BrowseState` split the same way (listing in the session, cursor and sort in the app). `Session::toggle_docker_item(key)`, `mark_docker_section(section)`, `docker_mark_needed(key)`, the `App` fields `docker_vm_before`, `docker_expect_gone` and `docker_check_gone` become `Session` fields; `reload_docker`, `browse(key)`, `list_dir`, `close_browse`, `docker_review_commands`, `docker_problems`, `docker_after_commands`.
  - Until Task 7, `App::on_tick` calls `session.poll_docker() -> bool` and `session.poll_browse() -> bool` (`true` = rebuild the view's lines).

- [ ] **Step 1:** Session test `removing_marks_adds_the_trim_and_unmarking_it_is_remembered`, from fixtures, without `App`.
- [ ] **Step 2:** Run (fail), move, point `ui` at `session.dock` (compiler-driven).
- [ ] **Step 3:** The gate; commit.

### Task 5: Time Machine

**Files:**
- Create: `src/session/snapshots.rs`
- Modify: `src/app/snappage.rs` (cursor and offset only), `src/app.rs`, `src/ui/snapshots.rs`

**Interfaces:**
- Produces: `session.snaps` (today's `SnapState` without `cursor`/`offset`), `toggle_snapshot(date)`, `mark_all_snapshots`, `measure(dates)`, `reload_snapshots`, `snap_review_commands`, `snapshots_deleted`, `poll_snapshots() -> bool` (`true` = the list changed).

- [ ] **Step 1:** Session test `a_snapshot_that_is_gone_loses_its_mark`.
- [ ] **Step 2:** Run (fail), move.
- [ ] **Step 3:** The gate; commit.

### Task 6: Lists, discovery and screens

**Files:**
- Create: `src/session/lists.rs`
- Modify: `src/app.rs`, `src/session/mod.rs`

**Interfaces:**
- Produces: `Session::show(&mut self, screen: Screen)` (the lazy starts and reloads that `goto` does today); fields `screen_shown: Screen`, `tool_entries`, `apps_work`, `build_work`, `tools_work`, `list_sort: SortBy`, `closed_groups`; `set_list_sort`, `set_group_open(&mut self, key: &str, open: bool)`, `rebuild_targets`, `settle_targets`, `targets_building`, `tools_looking`, `apps_looking`; `cmp_rows`.

- [ ] **Step 1:** Session test `showing_a_list_starts_discovery_once` (show `Targets` twice; `FakeRunner` records one round of queries).
- [ ] **Step 2:** Run it (fails to compile), then move the discovery, build and `poll_apps`/`poll_discovery`/`poll_targets` functions. Where `App` needs the cursor kept, it takes `sel_of(tcursor)` **before** polling, because line indices refer to the old list.
- [ ] **Step 3:** The gate (including the existing `targets_job_spawned` storm test); commit.

### Task 7: Jobs, review, held items and quitting

**Files:**
- Create: `src/session/flow.rs`, `src/session/poll.rs`
- Modify: `src/app.rs`

**Interfaces:**
- Consumes: Task 2's gate API, moved unchanged onto `Session`.
- Produces: `open_review`, `confirm`, `cancel`, `to_irreversible(id)`, `toggle_force`, `retry_forced`, `manual_copy`, `manual_ran`, `restore(item_id: &str)`, `ask_delete_forever(item_id: &str)`, `ask_empty_all`, `rescan(&mut self, folder: Option<&Arc<Node>>)` (`None` = all), `request_quit`, `command_status`, `held`.
  - `pub enum Change { Tree { gone: Vec<PathBuf>, replaced: Vec<Arc<Node>> }, List, Held, Docker, Snapshots, Free }`
  - `pub fn poll(&mut self) -> Vec<Change>`

- [ ] **Step 1:** Session tests: `quit_waits_for_a_delete_job`, `poll_reports_the_tree_change_after_a_delete`, `restore_of_an_unknown_id_is_a_notice`.
- [ ] **Step 2:** Run (compile failure), then move. `App::on_tick` becomes: remember the list key, `session.poll()`, then apply each `Change` to the view (truncate or replace `stack`, refresh rows, rebuild lines). The existing tests for a vanished folder must pass unchanged.
- [ ] **Step 3:** The gate; commit.

### Task 8: Finishing a quit that cannot be cancelled

**Files:**
- Modify: `src/session/flow.rs`, `src/jobs.rs` only if it cannot report completion today

**Interfaces:**
- Produces: `pub fn finish_now(&mut self)` — blocks until no job runs: cancels a running command through its `RunControl`, drops commands not yet started (also those queued behind a running move), lets a running move or permanent delete finish, and waits for its `Finished` event (never a sleep-for-an-estimate); records accounting; sets `should_quit`. Returns at once when idle. Phase 2 calls it from `RunEvent::Exit`.

- [ ] **Step 1:** Failing tests, with a sandbox and a `FakeRunner` whose command blocks until cancelled:
  - `finish_now_waits_for_the_delete_and_records_it`: after it returns, the files are in the holding folder, `accounting` shows them pending, no job remains.
  - `finish_now_cancels_the_command_and_skips_the_rest`: two commands; the first sees the cancel, the second never starts.
  - `finish_now_starts_no_command_after_a_move`: review with a folder and a command; the command never starts.
  - `finish_now_when_idle_returns_at_once`.
- [ ] **Step 2:** Run (fail), implement by polling the job and command events, run (pass).
- [ ] **Step 3:** The gate; commit.

### Task 9: Close the boundary

**Files:**
- Modify: `src/app.rs`, `src/app/*.rs`, `CLAUDE.md` (code map and the rules that now name `Session`), `docs/development.md`

- [ ] **Step 1:** Review what is left in `App`: only view state, navigation, input actions and applying `Change`s. Anything that decides what may be marked, confirmed, deleted or quit moves now.
- [ ] **Step 2:** Run `grep -nE 'tool_marks\.(insert|remove|retain)|marks\.(insert|remove|retain)' src/app.rs src/app/*.rs` and ignore test modules: expected no hit.
- [ ] **Step 3:** Update the docs; the gate; `cargo run -- --version`; commit.
