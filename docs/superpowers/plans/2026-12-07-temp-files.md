# Temporary files, per-user caches and logs Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Two new sections on Caches & Projects (Temporary files, Logs & crash reports) that list entries of `/private/tmp`, `$TMPDIR`, `/private/var/tmp`, the per-user cache folder, `~/Library/Logs` and the two `DiagnosticReports` folders, with open-file and recent-write protection, in the terminal and the desktop app.

**Architecture:** A discovery thread (like `discover_apps`) reads the roots, filters entries, and asks `lsof` which are open. `Session` hands the entries to `Policy::allow_temp` and to the list build, which adds two sections using the existing `TRow::locked` / `TRow::kept` rules. The delete job re-checks open files just before moving. The bridge and `gui-web` carry the lock text unchanged.

**Tech Stack:** Rust 2024, `libc` (already a dependency, for `confstr`), `CommandRunner`/`FakeRunner`, ratatui, Svelte (`gui-web`).

**Spec:** `docs/superpowers/specs/2026-12-07-temp-files-design.md`

## Global Constraints

- "Recent" is 24 hours (`RECENT_SECS = 24 * 3600`): newest mtime inside an entry newer than that makes it `kept` (bulk marks skip it).
- `Apple`-owned entries (name starts with `com.apple.`) and `SpeechModelCache` are `kept` (hand-mark only) with a note.
- A folder with one open file is locked as a whole; the lock text is `in use by <process>`, naming the holder so the user can quit it and press `r`.
- If `lsof` fails, every entry is locked with `could not check which files are open`.
- Never ask for a password: only entries owned by the current user whose parent folder the user can write (`elevate::can_write`) are listed; no elevation for these.
- Roots come from `confstr` (`_CS_DARWIN_USER_TEMP_DIR`, `_CS_DARWIN_USER_CACHE_DIR`), never typed paths; a root itself is never markable, nor the `…/0` and `…/X` siblings.
- Both front ends change in the same commit series; `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test`; in `gui-web` `pnpm format`, and rebuild and commit `dist`. Real commands never run in tests (`FakeRunner`); sandboxes only (`tempfile`).
- Add no dependency. Commit after each task (blanket permission for this repo).

## Review Focus

- `lsof` output with names that are not paths (`->0x…`, `pipe`, `*:80`) or contain spaces: ignored or kept whole, never a panic or a wrong match.
- A symlink in `/tmp` pointing at a protected place (`~/.ssh`): never listed, so never markable.
- An entry that disappears between discovery and the list build: skipped, no panic, no zero-size ghost row.
- Two entries whose names share a prefix (`/tmp/foo` and `/tmp/foobar`): an open file under `foobar` must not lock `foo` (match by path components, not string prefix).
- The same process holding several files under one entry: the lock names it once.

---

### Task 1: Open files

**Files:**
- Create: `src/catalog/openfiles.rs`
- Modify: `src/catalog/mod.rs` (add `pub mod openfiles;`)

**Interfaces:**
- Produces: `pub struct OpenFiles` with `pub fn holder_of(&self, path: &Path) -> Option<String>` (process name of the first open file equal to or under `path`, by path components) and `pub fn read_open_files(runner: &dyn CommandRunner, under: &[PathBuf]) -> Option<OpenFiles>` (`None` = the check failed). Parse is `pub fn parse_lsof(text: &str, under: &[PathBuf]) -> OpenFiles`.

- [ ] **Step 1: Write failing tests** in `openfiles.rs`: `parse_keeps_only_paths_under_the_roots` (input `p1\ncSafari\nn/private/tmp/a/f\nn->0x1\nnpipe\np2\ncGoogle Chrome Helper\nn/private/var/tmp/x y/z\n`, roots `/private/tmp` and `/private/var/tmp` → holders `/private/tmp/a/f`→`Safari`, `/private/var/tmp/x y/z`→`Google Chrome Helper`), `holder_matches_by_components` (open `/tmp/foobar/f` does not hold `/tmp/foo`), `read_returns_none_when_lsof_fails` (`FakeRunner` with no answer), `the_command_is_lsof_with_full_names` (spec args exactly `["-nP","+c","0","-F","pcn"]` at `/usr/sbin/lsof`).
- [ ] **Step 2: Run** `cargo test openfiles` — expect compile failure / FAIL.
- [ ] **Step 3: Implement** the three items. Parse by first character of each line (`p` new process, `c` command name, `n` path); keep a path only if it is absolute and starts with a root; store `Vec<(PathBuf, String)>` sorted by path; `holder_of` uses `partition_point` then `Path::starts_with`. `read_open_files` uses `runner.query(&CommandSpec::new("/usr/sbin/lsof", &[..]))` (look at `FakeRunner` for how a canned answer is keyed).
- [ ] **Step 4: Run** `cargo test openfiles` — PASS; `cargo fmt`.
- [ ] **Step 5: Commit** `feat: read which files are open (lsof)`.

### Task 2: Temp entries and the filter

**Files:**
- Create: `src/catalog/tempfiles.rs`
- Modify: `src/catalog/mod.rs`

**Interfaces:**
- Consumes: Task 1 `read_open_files`, `OpenFiles::holder_of`; `crate::elevate::can_write`.
- Produces:
  - `pub enum TempKind { Temp, Logs }`
  - `pub struct TempRoot { pub path: PathBuf, pub kind: TempKind, pub label: String }`
  - `pub struct TempEntry { pub path: PathBuf, pub kind: TempKind, pub root_label: String, pub hand_only: Option<String> /* note */, pub locked: Option<String> }`
  - `pub struct TempInput { pub entries: Vec<TempEntry> }`
  - `pub fn temp_roots(home: &Path) -> Vec<TempRoot>` (labels: `"/private/tmp"`, `"Temporary folder"`, `"/private/var/tmp"`, `"Per-user caches"`, `"~/Library/Logs"`, `"Crash reports"` for both DiagnosticReports folders)
  - `pub fn offer(name: &str, md: &std::fs::Metadata, uid: u32) -> bool` (the filter)
  - `pub fn hand_only_note(name: &str) -> Option<&'static str>`
  - `pub fn discover_temp(roots: &[TempRoot], runner: &dyn CommandRunner, uid: u32) -> TempInput`
  - `pub const RECENT_SECS: i64 = 24 * 3600;`

- [ ] **Step 1: Write failing tests** (all in a `tempfile` sandbox, roots passed in): `offer_drops_symlinks_sockets_pid_lock_files_and_foreign_owners` (a symlink, a unix socket via `std::os::unix::net::UnixListener::bind`, `a.pid`, `a.lock`, and a call with a different `uid`); `offer_drops_core_simulator_state` (`com.apple.CoreSimulator.SimDevice.X`); `discover_skips_entries_in_a_folder_the_user_cannot_write` (chmod 0o555 root); `discover_locks_an_entry_with_an_open_file_and_names_the_process` (FakeRunner lsof answer, assert `locked == Some("in use by Safari")`); `a_failed_lsof_locks_every_entry` (`could not check which files are open`); `apple_and_speech_model_entries_are_hand_only` (`com.apple.quicklook.X`, `SpeechModelCache`); `temp_roots_has_the_cache_and_temp_folders_and_not_the_siblings` (no path ends in `/0` or `/X`).
- [ ] **Step 2: Run** `cargo test tempfiles` — FAIL.
- [ ] **Step 3: Implement.** `temp_roots`: `confstr` via `libc::confstr` with a 1024-byte buffer, trailing `/` trimmed, `canonicalize`; skip a root that does not exist. `offer`: false for `!md.is_dir() && !md.is_file()` (symlink/socket/FIFO/device), `md.uid() != uid`, names ending `.pid`/`.lock`/`.sock`, names starting `com.apple.CoreSimulator.`. `discover_temp`: for each root list children, `symlink_metadata`, `offer`, parent writable, our holding folder is not known here (excluded later by `Policy`); open files from one `read_open_files(runner, &root paths)`; `locked` from `holder_of(path)`, or the failure text if `None`; `hand_only` from `hand_only_note` (`com.apple.` prefix → `"Apple's own cache: rebuilt on demand, the first start is slower"`; `SpeechModelCache` → `"Apple's speech models: downloaded again when needed"`).
- [ ] **Step 4: Run** `cargo test tempfiles` — PASS; `cargo fmt`; `cargo clippy --all-targets -- -D warnings`.
- [ ] **Step 5: Commit** `feat: find temporary files, caches and logs outside the home folder`.

### Task 3: Policy offers the listed entries

**Files:**
- Modify: `src/safety.rs` (`Policy` struct, `new`, `classify`, tests)

**Interfaces:**
- Produces: `Policy::allow_temp(&self, paths: Vec<PathBuf>)`; `classify` returns `Safety::Caution` for a listed path (and what is inside it) outside home, even when its name starts with `com.apple.`, never for a root, never when inside the holding folder.

- [ ] **Step 1: Write failing tests** next to the `allow_outside` tests: `listed_temp_entries_are_offered_as_caution` (an entry whose name is `com.apple.quicklook.X` is `Caution`, a file inside it `Caution`), `unlisted_siblings_and_the_root_stay_protected`, `allow_temp_does_not_replace_the_apps_set` (call `allow_outside` then `allow_temp`; both still offered).
- [ ] **Step 2: Run** `cargo test safety` — FAIL.
- [ ] **Step 3: Implement** a second `Mutex<Vec<PathBuf>>` field `temp_allowed` (default empty) and one extra branch in the outside-home arm of `classify`, before the `is_apple_path` test, using `path.starts_with(a)` on the listed entries.
- [ ] **Step 4: Run** `cargo test safety` — PASS.
- [ ] **Step 5: Commit** `feat: Policy offers the temporary entries a page listed`.

### Task 4: Sections, rows and the lock text

**Files:**
- Modify: `src/targets.rs` (`SectionKind`, `Page`, `BuildSource`, `Targets::build`, `Group`, new `add_temp_groups`), `src/ui/targets.rs` (section colour, lock suffix), `src/session/lists.rs` (`rebuild_targets` fills `BuildSource.temp`)
- Test: `src/targets.rs` tests module

**Interfaces:**
- Consumes: Task 2 `TempInput`, `TempEntry`, `RECENT_SECS`.
- Produces: `SectionKind::Temp` (title `TEMPORARY FILES`, key `temp`) and `SectionKind::Logs` (title `LOGS & CRASH REPORTS`, key `logs`), both `Page::Caches`, appended to `ALL` (now 17); `BuildSource.temp: Option<Arc<TempInput>>`; `Group::lock_tag(&self, t: &TRow) -> Option<String>` (`"running"`, `"Apple's"`, or the `locked` text); one group per root label.

- [ ] **Step 1: Write failing tests**: `temp_entries_become_rows_in_two_sections` (sandbox entries, `TempInput` with one Temp and one Logs entry → groups in `SectionKind::Temp` and `Logs`); `a_locked_entry_keeps_the_holder_in_its_lock` (`locked == Some("in use by Safari")`, `lock_tag` returns exactly that); `an_entry_newer_than_24_hours_is_kept_and_an_older_one_is_not` (set mtimes with `filetime`-free `std::fs::File::set_modified`); `hand_only_entries_are_kept_and_carry_their_note`; `an_entry_that_vanished_is_skipped` (delete it before `build`).
- [ ] **Step 2: Run** `cargo test targets::tests::temp` — FAIL.
- [ ] **Step 3: Implement.** Add the enum variants and fix every `match` (compiler lists them: `title`, `key`, `page`, `ui/targets.rs::section_line` colours Temp=`Color::LightCyan`, Logs=`Color::LightYellow`). `add_temp_groups` mirrors the leftovers path: build a `GroupSpec` per root with one `PartSpec` per entry, measure with `place_row` on `bg::walk_pool()`, then `kept = recent || hand_only.is_some()`, `locked = entry.locked`, `note` = hand-only note, else `Some("modified <age> ago")` is not needed: leave `note: None`, `safety = policy.classify(path)`, `regen` = the root label. Rows whose `place_row` is `None` are skipped. In `ui/targets.rs` replace the `(running)`/`(Apple's)` suffix with `lock_tag` wrapped in parentheses (`"  ({tag})"`).
- [ ] **Step 4: Run** `cargo test targets` and `cargo clippy --all-targets -- -D warnings` — PASS.
- [ ] **Step 5: Commit** `feat: Temporary files and Logs sections on Caches & Projects`.

### Task 5: Session reads the folders and re-checks before deleting

**Files:**
- Modify: `src/session/mod.rs` (fields), `src/session/lists.rs` (`start_temp_discovery`, `poll_temp`, call from `show`), `src/session/poll.rs` (call `poll_temp`), `src/session/flow.rs` (pass the guard), `src/jobs.rs` (`start_guarded`, `run_move` skips busy items)
- Test: `src/session/lists.rs` tests, `src/jobs.rs` tests

**Interfaces:**
- Consumes: Tasks 2–4.
- Produces: `Session::start_temp_discovery()` (once, on a thread; reset by `rescan_everything` so `r` reads again), `Session::poll_temp()` (calls `policy.allow_temp` with the entry paths, stores `temp_input`, `rebuild_targets`), `pub type InUse = Arc<dyn Fn(&[PathBuf]) -> Vec<(PathBuf, String)> + Send + Sync>`, `DeleteJob::start_guarded(holding, policy, items, mode, elevator, in_use: InUse)` (`start_with` calls it with a guard that returns nothing). A busy item is not moved and is reported as `DeleteEvent::Failed { error: "in use by <process>: left where it was" }`.

- [ ] **Step 1: Write failing tests**: in `session/lists.rs` `showing_caches_reads_the_temp_folders_once` (sandbox roots via a test setter like `with_app_roots`: add `Session::with_temp_roots(Vec<TempRoot>)`, assert entries land and a second `show` does not rerun the runner) and `listed_temp_entries_are_markable_and_a_locked_one_is_not`; in `jobs.rs` `an_item_the_guard_reports_in_use_is_not_moved` (guard returns `(path, "Safari")`; assert the path still exists, one `Failed` event with `in use by Safari`, the other item moved).
- [ ] **Step 2: Run** `cargo test temp` and `cargo test jobs` — FAIL.
- [ ] **Step 3: Implement.** Session fields mirror `apps_*` (`temp_input: Option<Arc<TempInput>>`, `temp_rx`, `temp_started`, `temp_roots: Vec<TempRoot>` defaulting to `temp_roots(home)`). `show(Screen::Targets)` calls `start_temp_discovery`. In `flow.rs` build the guard: a closure capturing `runner` and the set of listed temp paths; for the items that are in that set it runs `read_open_files(runner, parents)` once and returns `holder_of` for each; `None` from `read_open_files` reports every such item as `could not check which files are open`.
- [ ] **Step 4: Run** `cargo test` — PASS (whole suite: other tests construct `Session` and must still pass).
- [ ] **Step 5: Commit** `feat: read the temp folders once and re-check open files before moving`.

### Task 6: Bridge and desktop app match

**Files:**
- Modify: `src/bridge/lists.rs` (row `locked: Option<String>` from `Group::lock_tag`; section list), `gui-web/src/types.ts`, `gui-web/src/List.svelte`, `gui-web/src/ListInspector.svelte` if the lock text needs a line, rebuilt `gui-web/dist`
- Test: `src/bridge/lists.rs` tests (update the `locked: Some("running")` fixtures), `gui-web` tests if present

**Interfaces:**
- Consumes: `Group::lock_tag`, `SectionKind::{Temp, Logs}` keys.
- Produces: bridge row `locked: string | null` carrying `"running"`, `"Apple's"` or `"in use by X"`; the page shows `r.locked` as is.

- [ ] **Step 1: Write failing tests**: `a_temp_row_exposes_its_holder_to_the_page` (row `locked == Some("in use by Safari")`, `kept` true for a recent one); update `bridge/lists.rs:1128` to the new text.
- [ ] **Step 2: Run** `cargo test bridge` — FAIL.
- [ ] **Step 3: Implement** the bridge field (`clean_text` on it), change `types.ts:357` to `locked: string | null`, in `List.svelte:469-471` show `{r.locked}` instead of the apple/running ternary, check `nav`/section handling for any switch over section keys.
- [ ] **Step 4: Run** `cargo test`, then in `gui-web`: `pnpm format`, `pnpm check` (or the project's check script from `docs/development.md`), `pnpm build`; commit `dist`.
- [ ] **Step 5: Commit** `feat: the desktop app shows the temporary sections and who holds a folder`.

### Task 7: Docs, end-to-end and release note

**Files:**
- Modify: `CLAUDE.md` (code map, rules: new `catalog/openfiles.rs`, `catalog/tempfiles.rs`, `Policy::allow_temp`, `DeleteJob::start_guarded`), `README.md`, `docs/features.md`, `docs/safety.md`, `docs/known-limits.md` (delete-time window; a locked folder stays locked until its app quits), `CHANGELOG.md` (Added under Unreleased), the spec (deviation: a busy item at delete time is reported as failed text, not a separate "skipped" kind)

- [ ] **Step 1: Write the docs** as listed above.
- [ ] **Step 2: Run** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo build && python3 -I scripts/smoke_pty.py target/debug/maccleanup`.
- [ ] **Step 3: Real-machine read-only check:** add an `#[ignore]` test `real_temp_report` in `tempfiles.rs` that prints roots, entry count, locked ones and sizes; run `cargo test real_temp_report -- --ignored --nocapture`; confirm `SpeechModelCache` is hand-only and `com.apple.CoreSimulator.*` is absent.
- [ ] **Step 4: Commit** `docs: temporary files, caches and logs`.
