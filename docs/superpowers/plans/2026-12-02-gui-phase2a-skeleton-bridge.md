# GUI Phase 2a (skeleton, bridge, mockups) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix the Phase 1 leftovers that shape the bridge (on `main`), then build the Tauri skeleton, a tested bridge between `Session` and a web page, a fake-transport test harness, and clickable mockups the owner approves.

**Architecture:** The bridge is plain Rust in the library (`src/bridge/`, no Tauri types) so it is testable without a window: it owns a `Session` plus the GUI's view state, turns them into serde snapshots, and accepts only opaque-id commands. `src/bin/maccleanup-gui/` is thin Tauri glue (a snapshot thread and command handlers). `gui-web/` (Svelte 5, TypeScript, Vite, pnpm) talks to one `Transport` interface; Playwright runs it against a fake.

**Tech Stack:** Rust 2024 (MSRV 1.95), Tauri 2 (spike: tauri 2.13.0, tauri-build 2.8.0), Svelte 5, Vite, pnpm, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-01-gui-design.md` (sections 6, 7, 8, 12). Roadmap: `docs/superpowers/plans/2026-12-01-gui-roadmap.md`. Owner's reason (2026-12-02): nicer visuals, mouse-first use, an experiment.

## Global Constraints

- Tasks 1 to 3 are on `main`, releasable at every commit, TUI unchanged except where a task says so. Tasks 4 to 8 are on branch `gui` (created from `main` after Task 3); nothing from it reaches `main` before phase 4.
- Gate after every task: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo build && python3 -I scripts/smoke_pty.py target/debug/maccleanup`. From Task 4 on, also the same clippy and test with `--features gui`.
- `src/session/` and `src/bridge/` must not use `ratatui`, `tauri`, `crate::ui`, `crate::input`, `crate::glyphs`, `crate::anim`, `crate::app` (extend `tests/session_is_ui_free.rs` to `bridge`, and ban `tauri` there too). `cargo install maccleanup` (no features) compiles no Tauri crate and needs no Node.
- Dependencies only through `cargo add` / `pnpm add`. Check each library's current docs (context7) before using it; the spike's versions are a starting point.
- The page is a trust boundary (spec section 7): it names things only by ids the last snapshot listed, never sends a path or command text, and file names are never inserted as HTML (no `{@html}`).
- No real tool command runs in tests; Rust tests use `tempfile` sandboxes and `FakeRunner`; a binary run uses a throwaway `HOME`.
- `docs/superpowers/plans/` and `CLAUDE.md` change in the commit that makes them wrong; `CHANGELOG.md` gets a line for Tasks 1 and 2 only.
- Decision of this plan: the Tauri glue exposes **no confirm or delete command** in 2a (quit wiring is the first task of 2b, and a delete must not run in a window that cannot defer a quit). The bridge supports confirm; only Rust tests call it.

## Review Focus

- A ToBeDeleted folder that is read-only, or a `manifest.lock` left by a `sudo` run: the app still starts and lists; a move is refused with an error (Task 2).
- A confirm carrying the id of a dialog that was replaced after the page drew it: nothing runs (Task 5).
- A command naming a row id from an older snapshot, a malformed id, or one from another page: refused, no state change (Task 5).
- Force toggled after the last command was shown: `y` refused until the view reports the end again (Task 1).
- A file name with control characters, invalid UTF-8 or `<script>` in a snapshot: serialises, shows cleaned, never as markup (Tasks 5 and 7).

---

### Task 1: `f` (force) makes the review "not seen" again

**Files:** Modify `src/session/flow.rs` (`toggle_force`, ~line 137; tests at the bottom).

**Interfaces:** Consumes `Session::commands_shown`, `report_commands_shown(DialogId)`, `confirm(DialogId, Consent) -> bool`. Produces nothing new.

- [ ] **Step 1: Failing test** `forcing_a_command_needs_the_end_shown_again` beside the other review tests: open a review with a forceable command (copy how the nearby tests build one), `report_commands_shown(id)`, `toggle_force()`, assert `!confirm(id, Consent::Explicit)` and the dialog is still open; `report_commands_shown(id)` again, then confirm is accepted.
- [ ] **Step 2:** `cargo test forcing_a_command` fails.
- [ ] **Step 3:** In `toggle_force`, set `self.commands_shown = false` when at least one command changed. Check that `ui::draw` reports the end again on the next frame (it calls `report_commands_shown` every frame the end is visible), so the TUI needs no change; add a line to `docs/known-limits.md` only if it does not.
- [ ] **Step 4:** Gate passes. Remove the matching line from the roadmap's "Left from Phase 1" list.
- [ ] **Step 5:** Commit `fix: forcing a command asks for the end of the review to be shown again`.

### Task 2: read-only ToBeDeleted does not stop the app

**Files:** Modify `src/softdelete.rs` (`guard`, `list`, `Holding::open`; tests in the same file).

**Interfaces:** Produces `fn guard_read(&self) -> io::Result<Option<ManifestGuard<'_>>>` (private). Every writer keeps `guard()` and still fails closed.

- [ ] **Step 1: Failing tests** (existing sandbox helpers in this file): `read_only_holding_still_lists` (items already recorded; `chmod 0o555` on the holding dir and `0o444` on `manifest.lock`; `Holding::open(dir)` is `Ok`, `list()` returns the items, `total()` too) and `read_only_holding_refuses_a_move` (`move_in` returns `Err`, the source file still exists). Use the `Restore` guard the file already has so the sandbox can be deleted.
- [ ] **Step 2:** Run them; the first fails at `open` or `list`.
- [ ] **Step 3:** `guard_read`: open the lock file read-only if it exists and `lock_shared` it; if it does not exist return `Ok(None)` (nothing can be writing under a lock nobody ever created). `list` uses it. `Holding::open` must not write when `manifest.json` exists; creating the folders and the manifest stays as is when it does not.
- [ ] **Step 4:** Gate; `cargo test softdelete` passes, `unlockable_list_refuses_the_move` still passes.
- [ ] **Step 5:** `CHANGELOG.md` Fixed line; commit `fix: a read-only ToBeDeleted folder no longer stops the app from starting`.

### Task 3: `DialogId` raw form, and the session's fields closed to other crates

**Files:** Modify `src/session/types.rs` (`DialogId`), `src/session/mod.rs` (field visibility), `tests/render.rs` and any other file the compiler names.

**Interfaces:** Produces `impl DialogId { pub fn raw(self) -> u64; pub fn from_raw(raw: u64) -> DialogId }`. `from_raw` is how a page's number becomes an id; a wrong number is harmless because `confirm` compares it with `dialog_id`.

- [ ] **Step 1: Failing test** in `session/types.rs`: `dialog_id_round_trips_through_raw`.
- [ ] **Step 2:** Implement both functions.
- [ ] **Step 3:** Change the 26 `pub` fields of `Session` to `pub(crate)`. Integration tests (`tests/*.rs`) and the future bin are other crates: give each field they still need a small read method (`dialog()`, `marks()`, and so on) rather than reopening the field. Existing in-crate code is untouched.
- [ ] **Step 4:** Gate. Record in `CLAUDE.md` code map (session line): "fields are `pub(crate)`; the GUI bin reaches the session only through methods and `bridge`".
- [ ] **Step 5:** Commit `refactor: close the session's fields to other crates`. Then `git switch -c gui`.

### Task 4: Tauri skeleton on `gui`

**Files:** Create `build.rs`, `tauri.conf.json`, `capabilities/default.json`, `icons/icon.png`, `src/bin/maccleanup-gui/main.rs`, `gui-web/` (`package.json`, `vite.config.ts`, `tsconfig.json`, `index.html`, `src/main.ts`, `src/App.svelte`), `gen/schemas/` (generated, committed), `gui-web/dist/` (generated, committed). Modify `Cargo.toml`, `.github/workflows/ci.yml`, `.gitignore`.

**Interfaces:** Produces the `gui` feature and `[[bin]] maccleanup-gui`. Copy the `Cargo.toml` shape from spec section 12 (`default-run = "maccleanup"`, the `include` list replacing `exclude`, `gui = ["dep:tauri", "dep:tauri-build", "tauri/custom-protocol"]`, `required-features`); `signal-hook` is left out until 2b. `tauri.conf.json` and the capability (window `main`, `core:default` only, no shell or fs plugin) are as spec section 12 gives them, CSP included.

- [ ] **Step 1:** `cargo add tauri --optional`, `cargo add --build tauri-build --optional` (features per current docs), then edit the `[features]`, `[[bin]]`, `include` parts of `Cargo.toml` by hand (not manifest dependency lines, so no package-manager command exists for them; say so in the commit).
- [ ] **Step 2:** `build.rs` does its work only under `#[cfg(feature = "gui")]` and fails with "build gui-web first" if `gui-web/dist/index.html` is missing.
- [ ] **Step 3:** `gui-web`: `pnpm create`-free manual setup with `pnpm add -D svelte vite @sveltejs/vite-plugin-svelte typescript svelte-check` and `pnpm add @tauri-apps/api`; page shows "MacCleanup". `pnpm build` writes `dist/`.
- [ ] **Step 4:** `main.rs`: `Builder::default().run(generate_context!())`, window title "MacCleanup", minimum size 900x600 (the GUI's replacement for `too_small`, spec section 6).
- [ ] **Step 5: Verify:** `cargo build --features gui --bin maccleanup-gui` succeeds; `cargo build` (no features) compiles no `tauri` (`cargo tree -e normal | grep -c tauri` prints 0); `cargo package --list --allow-dirty | grep gui-web/dist` lists the page; running the binary from a terminal with a throwaway `HOME` shows the window (look at it with the computer-use screenshot tool).
- [ ] **Step 6:** CI: `ci.yml` also runs on pushes to `gui`; add steps `cargo clippy --all-targets --features gui -- -D warnings`, `cargo test --features gui`, `pnpm -C gui-web install --frozen-lockfile`, `pnpm -C gui-web build`, `pnpm -C gui-web exec svelte-check`, and `git diff --exit-code gui-web/dist gen/schemas`.
- [ ] **Step 7:** Format with `prettier -w` for TypeScript and Svelte files. Commit `feat: Tauri skeleton behind --features gui`. Push `gui` and read the first CI run (the first Apple Silicon GUI build); fix what it shows.

### Task 5: the bridge core (`src/bridge/`, no Tauri)

**Files:** Create `src/bridge/mod.rs` (`Bridge`, `Command`, `CommandError`), `src/bridge/snapshot.rs` (serde views). Modify `src/lib.rs` (`pub mod bridge;`), `tests/session_is_ui_free.rs`. `serde` and `serde_json` are already dependencies.

**Interfaces:**
- `Bridge::new(session: Session) -> Bridge`; the view state is the folder shown (`Arc<Node>`), `SortBy`, filter text, and `rows: Vec<PathBuf>` plus an `epoch: u64` that the last snapshot listed.
- `Bridge::snapshot(&mut self) -> Snapshot` calls `session.poll()` and repairs the folder on `Change::Gone` (to the parent, like `App`); `Bridge::snapshot_if_changed(&mut self) -> Option<Snapshot>` returns `None` when the serialised JSON equals the last one sent (shortcut: compares whole JSON, upgrade to dirty flags if profiling shows cost).
- `Snapshot { seq: u64, screen: String, free_now: u64, notice: Option<String>, dialog: Option<DialogView { id: u64, kind: String, needs_y: bool, commands: usize }>, explorer: ExplorerView { path: String, rows: Vec<RowView>, total_rows: usize, scanning: bool } }`; `RowView { id: String, name: String, is_dir: bool, size: u64, disk: u64, frees: Option<u64>, mtime: i64, mark: MarkView, queued: bool }`. Row `id` is `"{epoch}:{index}"`. Names pass through the same cleaning `ui::clean` does, moved to a shared place if it is in `ui` (a function both may call; do not make `bridge` use `ui`). Rows are capped at 500 in 2a with `total_rows` the true count (windows come in 2b).
- `#[derive(Deserialize)] #[serde(tag = "type", rename_all = "snake_case")] enum Command { OpenFolder { id: String }, Up, ToggleMark { page: String, id: String }, CommandsShown { dialog: u64 }, ToIrreversible { dialog: u64 }, Confirm { dialog: u64, explicit: bool } }`.
- `Bridge::handle(&mut self, Command) -> Result<(), CommandError>`; `CommandError` variants `UnknownRow`, `WrongPage`, `StaleDialog`, `Refused(String)`. Row ids are accepted only if `epoch` matches and the index is inside `rows`; `ToggleMark.page` must equal the page the snapshot shows; dialog commands pass `DialogId::from_raw` straight to the session, which does the real check, and a refusal comes back as `Refused` with the session's notice.

- [ ] **Step 1: Failing tests** in `src/bridge/mod.rs` (sandbox session from `testutil`, which may need a `pub(crate)` constructor for a bridge): `snapshot_lists_the_folder_with_opaque_ids`; `unknown_row_id_is_refused_and_changes_nothing` (also `"x"`, `"1:99999"`, an id from before a rescan); `a_path_is_not_an_id` (`"/Users/x/file"` refused); `toggle_mark_on_the_wrong_page_is_refused`; `a_stale_dialog_id_confirms_nothing` (open a review, snapshot, replace it with another dialog, then `Confirm` with the first id: `Err`, nothing deleted); `confirm_needs_commands_shown_first` (review with a command, `Confirm{explicit:true}` refused until `CommandsShown`); `odd_names_serialise_and_are_cleaned` (control characters, invalid UTF-8 via `OsStr::from_bytes`, `<script>`: valid JSON, name contains no control character); `unchanged_session_gives_no_second_snapshot`; `opened_folder_that_disappears_moves_to_the_parent`.
- [ ] **Step 2:** `cargo test bridge` fails (module missing).
- [ ] **Step 3:** Implement. Row building reuses `Scanner::list_children` and `cmp_rows` exactly as `App::refresh_rows` (`src/app.rs:453`) does; marks go through `Session::toggle_path` / `mark_state`, never a copy of their rules. A folder opens only if its row has a scan `node`.
- [ ] **Step 4:** Extend the UI-free test to `src/bridge`; run the gate with and without `--features gui`.
- [ ] **Step 5:** Commit `feat: bridge between the session and a web page`.

### Task 6: Tauri glue for the bridge

**Files:** Modify `src/bin/maccleanup-gui/main.rs`; create `src/bin/maccleanup-gui/glue.rs`, `capabilities/default.json` (permit our commands only).

**Interfaces:** Consumes `Bridge`. Produces Tauri commands `command(cmd: Command) -> Result<(), String>` (**rejecting `Confirm`**, see Global Constraints) and `start_snapshots(on_snapshot: Channel<Snapshot>)`; flags `[PATH]`, `--holding-dir`, `--no-animation` (reuse `cli.rs` parsing; not `--ascii`). A start-up error prints a message and exits with the TUI's exit code.

- [ ] **Step 1: Failing test** `confirm_is_not_reachable_from_the_page` (a unit test on the glue's command function, which is plain Rust taking `&Mutex<Bridge>`).
- [ ] **Step 2:** Implement: `Mutex<Bridge>` in Tauri state; a thread calls `snapshot_if_changed` every 100 ms (at most 10 per second) and sends through the channel; commands lock, call `handle`, and map errors to strings. Nothing slow runs on the window thread: the lock is held only for one `handle` or one `poll`.
- [ ] **Step 3: Verify** by building and running with `--holding-dir` on a temp folder and a small sandbox root; the window shows nothing yet (Task 7 draws it); `RUST_LOG`-free: print one line to stderr per snapshot for the check, then remove it.
- [ ] **Step 4:** Gate with `--features gui`; commit `feat: GUI glue for the bridge`.

### Task 7: page transport, fake and Playwright harness

**Files:** Create `gui-web/src/transport.ts` (interface), `transport.tauri.ts`, `transport.fake.ts`, `gui-web/src/Explorer.svelte` (plain list, no styling beyond usable), `gui-web/tests/explorer.spec.ts`, `gui-web/playwright.config.ts`. Mirror the Rust `Snapshot` and `Command` as TypeScript types in `gui-web/src/types.ts`.

**Interfaces:** `interface Transport { subscribe(cb: (s: Snapshot) => void): () => void; send(cmd: Command): Promise<void> }`. The fake lets a test push snapshots and records sent commands. Selection of the transport: `window.__TAURI_INTERNALS__` present means Tauri, otherwise the fake (also chosen by `?fake` in the URL for the dev loop).

- [ ] **Step 1: Failing Playwright tests** (`pnpm add -D @playwright/test`; run `pnpm exec playwright install chromium`): `shows_rows_from_a_snapshot`; `clicking_a_folder_sends_open_folder_with_its_id`; `a_name_with_markup_is_shown_as_text` (`<img src=x onerror=...>` appears literally and no `img` element exists); `ctrl_c_style_noise_does_nothing` is not needed.
- [ ] **Step 2:** Implement the components; render names with Svelte text interpolation only.
- [ ] **Step 3:** Add the CSP check: Playwright serves `dist/` with the same CSP header from `tauri.conf.json` and the page still works.
- [ ] **Step 4:** `pnpm build`, commit rebuilt `dist/`; CI step from Task 4 passes. Run the real app once and compare the Explorer rows with `cargo run --release -- <same root>`.
- [ ] **Step 5:** Format with prettier; commit `feat: page transport with a fake for browser tests`.

### Task 8: clickable mockups, then the gate

**Files:** Create `gui-web/mockups/` (`index.html`, `explorer.html`, `list.html`, `review.html`, `mock.css`, `mock.js`): plain HTML, CSS and a little JS, not part of `dist/`.

- [ ] **Step 1:** Ask the owner whether to use the visual companion in the browser (its own message, per the brainstorming skill), then build: **Explorer** (sidebar in `SIDEBAR` order, column headers Name, Size, On disk, Frees, Modified with sort arrows, checkboxes, totals line, free-space gauge, nested treemap pane with hover tooltip, bar-graph toggle); **one list page** (Caches & Projects: sections, groups, command rows, fold arrows); **review dialog** (grow-in, file list, command block that scrolls, the confirm button that is not the default, the `x` path to the irreversible question); **light and dark** via `prefers-color-scheme` plus a toggle. Every control the owner might try responds (click, hover, sort, fold, open and close the dialog). Fake data comes from a real scan (`cargo run` on this repo's `target/` folder) pasted as JSON.
- [ ] **Step 2:** Run the mockups with Playwright screenshots (light, dark, dialog open, narrow window at the 900x600 minimum) and look at each.
- [ ] **Step 3: Gate.** Give the owner the path and a one-line list of the design calls made (palette, type, density, motion). **Stop. Phase 2b is not written until the owner approves or asks for changes**; apply requested changes and ask again. Record the approval, with the date, in the roadmap and the spec's section 7 "Look".
- [ ] **Step 4:** Commit `docs: GUI mockups for approval`.

---

## Self-review (done when writing)

- Spec coverage: roadmap items 1 (Tasks 4), 2 (Task 8), 3 (Tasks 5 to 7) and the four bridge-shaping leftovers: `pub` fields (3), `dialog_id` at handling time (5, ids come from the snapshot), `toggle_target` page (5), `f` (1), lock (2). Not here by design: quit wiring, signals, Explorer styling and treemap, dialogs in the real page (2b); the leftovers "re-sized after set-wise figure" and `BrowseState` stay on the roadmap list.
- Names used across tasks: `Bridge`, `Command`, `CommandError`, `Snapshot`, `RowView`, `DialogView`, `DialogId::raw/from_raw`, `guard_read`.
- Proportion: code appears only as signatures and test names.
