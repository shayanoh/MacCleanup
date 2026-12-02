# GUI Phase 2b (quit, real Explorer, delete dialogs) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** On branch `gui`, turn the 2a skeleton into a working Explorer window in the approved look: every quit route safe, the real Explorer with treemap and hover link, the whole delete flow with its consent rules, ToBeDeleted, and the app icon in the Dock.

**Architecture:** The bridge (`src/bridge/`, plain Rust) grows commands and views for sort, filter, review, dialogs and ToBeDeleted. The glue (`src/bin/maccleanup-gui/`) owns everything native: the menu, quit routes, signals, the Dock icon and the **native confirmation** for irreversible steps. The page (`gui-web/`) ports the mockups (`gui-web/mockups/`, approved 2026-12-02) to Svelte components over the existing `Transport`.

**Tech Stack:** as 2a (Rust 2024, Tauri 2.13, Svelte 5, Vite 8, TypeScript 6, pnpm, Playwright); plus `tauri-plugin-dialog` or `rfd` for the native confirmation and `objc2-app-kit` for the Dock icon (decide with Context7 at Task 3 and Task 4; both behind `gui`, via `cargo add`).

**Spec:** `docs/superpowers/specs/2026-12-01-gui-design.md` (sections 7, 8, 12). Roadmap: `docs/superpowers/plans/2026-12-01-gui-roadmap.md` (Phase 2 items 4 to 6). Mockups: `gui-web/mockups/index.html`. Plan 2a: `2026-12-02-gui-phase2a-skeleton-bridge.md`.

## Owner decisions (2026-12-02)

- The look is **approved**. One change: hovering a row in the list highlights its tile in the treemap, and hovering a tile highlights its row. No scrolling: a row out of view stays out of view. (Done in the mockups, commit `90edf6f`; Task 7 builds it into the page.)
- Owner asked for an app icon: designed (`icons/icon.svg`, treemap tiles with one hatched "marked" tile lifted out), rendered to `icons/icon.png`, `32x32.png`, `128x128.png`, `128x128@2x.png`, `icon.icns`, listed in `tauri.conf.json` `bundle.icon`. It must show in the Dock and become the bundle icon later (Task 4).

## Global Constraints

- Everything of 2a still holds: no Tauri type in `src/session/` or `src/bridge/` (`tests/session_is_ui_free.rs`); the page names things only by ids from the last snapshot and never sends a path or command text; names never become HTML (no `{@html}`); dependencies only through `cargo add` / `pnpm add`; Context7 before using a library; no `--force` flag on the user's behalf; no real tool command in tests.
- Gate after every task: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` both with and without `--features gui`; `prettier -w` on changed web files; `pnpm -C gui-web check build test`; commit `gui-web/dist` and `gen/schemas` when they change (CI checks they equal a rebuild); `cargo build && python3 -I scripts/smoke_pty.py target/debug/maccleanup`.
- The TUI must not change behaviour. A session rule needed by both front ends goes into `src/session/` with a test, never only into the bridge.
- Ruling (decided here, spec section 7 asked for it): **irreversible steps are confirmed natively from Rust.** Any dialog whose `needs_y` is true (a review with commands, irreversible, delete forever, empty all, quit warning) is confirmed only after a native macOS dialog, shown by the glue, answered yes. A page cannot confirm one by itself. A plain soft-delete review (no commands, `needs_y` false) is recoverable from ToBeDeleted and is confirmed by the page's button. Cost if wrong: one extra native click per irreversible step.
- Ruling: `Command::Confirm` loses its `explicit` field. Consent is `Explicit` only when the bridge confirms after the native yes (`Bridge::confirm_after_native`); the page can never send `Consent::Explicit`.
- Ruling: while a review has commands, "last command shown" stays the page's claim (`CommandsShown`). It is not a safety gate against a hostile page, only against a hurried user; the native dialog is the gate against a hostile page. Say so in the code comment.
- Nothing prints with `println!`/`eprintln!` on any quit path; `writeln!` with the error ignored only.
- The window thread never blocks: the native dialog runs from the command handler's worker thread (`blocking_show`), never from the main thread.

## Review Focus

- Dock Quit or Cmd+Q (predefined item) while a 20 s delete runs: the process stays until the job reports finished, no half-written file, the summary prints once (Task 3).
- A compromised page sends `Confirm` for an irreversible dialog: nothing runs without the native yes; sending it twice shows one dialog (Task 1, Task 3).
- A dialog replaced between the page's click and the handler (stale id): nothing runs, the native dialog (if shown) does not confirm the new one (Task 1).
- A folder with 40 000 entries, names with newlines, bidi controls, `<script>`: rows window at `ROW_CAP`, sort and filter run in Rust, nothing is markup (Tasks 2 and 6).
- A rescan while the page is sorted and filtered: marks, selection and hover survive by id; ids from before the rescan are refused (Tasks 2 and 6).

---

### Task 1: Bridge commands for the delete flow, with the native-confirm gate

**Files:** Modify `src/bridge/mod.rs`, `src/bridge/snapshot.rs`; test in `src/bridge/mod.rs`.

**Interfaces:**

- Consumes: `Session::open_review`, `to_irreversible(DialogId)`, `confirm(DialogId, Consent)`, `cancel`, `toggle_force`, `retry_forced`, `manual_copy`, `manual_ran`, `request_quit`, `dismiss_quit_warning`.
- Produces: `Command` gains `OpenReview`, `Cancel`, `ToggleForce`, `RetryForced`, `ManualCopy`, `ManualRan`, `Quit`; `Command::Confirm { dialog: u64 }` (no `explicit`). New `pub enum Outcome { Done, AskNative(NativePrompt) }`, `pub struct NativePrompt { pub dialog: u64, pub title: String, pub body: String }` (text built in Rust from the dialog: counts, sizes, "deleted for good, cannot be undone"). `Bridge::handle(&mut self, Command) -> Result<Outcome, CommandError>` (was `Result<(), _>`). `Bridge::confirm_after_native(&mut self, dialog: u64) -> Result<(), CommandError>` re-checks the id against the **current** dialog and calls `confirm(id, Consent::Explicit)`.

- [ ] **Step 1: Failing tests** (sandbox `Session` as in the existing bridge tests): `confirm_of_an_irreversible_dialog_asks_native_and_does_not_run`; `confirm_after_native_runs_it`; `confirm_after_native_with_a_stale_id_does_nothing` (dialog replaced between); `plain_soft_review_confirms_without_native`; `a_page_cannot_confirm_a_quit_warning_alone`; `open_review_with_nothing_marked_is_refused`; `quit_goes_through_request_quit` (job running → deferred; held items → warning dialog opens).
- [ ] **Step 2: Implement** the variants in `handle`/`apply`. `Confirm` on a `needs_y` dialog returns `AskNative` and changes nothing; otherwise `confirm(id, Consent::Click)` (use the existing non-explicit consent). `OpenReview` is refused with `Refused("nothing marked")` when `marks` is empty and with the session's own refusal when a job or dialog is open.
- [ ] **Step 3: Update the glue's `dispatch`** only enough to compile (still rejects `Confirm`; Task 3 wires it). Run the gate.
- [ ] **Step 4: Commit** `feat: bridge commands for the delete flow with a native-confirm gate`.

### Task 2: Bridge views: sort, filter, details, dialogs, tray, ToBeDeleted

**Files:** Modify `src/bridge/mod.rs`, `src/bridge/snapshot.rs`; create `src/bridge/dialogs.rs` (dialog bodies) and `src/bridge/held.rs` (ToBeDeleted view); tests beside them.

**Interfaces:**

- Produces commands: `SetSort { by: SortKey }` (`name|size|disk|frees|modified`, cycles descending then ascending on repeat), `SetFilter { text: String }` (empty clears; max 200 chars, longer is cut), `Show { page: PageName }` (`explorer|tobedeleted` now), `Restore { id }`, `AskDeleteForever { id }`, `AskEmptyAll`, all through the session's own methods; ids for held items are `"{epoch}:{index}"` like rows.
- Produces views: `Snapshot` gains `sort`, `filter`, `animate: bool` (from `--no-animation`), `tray: TrayView { marked: usize, frees: Option<u64>, free_after: Option<u64> }` (`joint_frees()`; `None` while it is computing), `gauge: GaugeView { total, free_now, free_start, pending }`, `held: HeldView { items: Vec<HeldItemView{id,name,size,when}>, total }`. `RowView` gains `kids: Vec<KidView { name, size, safety: &'static str }>` (at most 12 largest, from the scan node, for treemap nesting) and `safety: &'static str` (`safe|caution|guard`, from the session's classification, never recomputed in the page). `DialogView` gains `body: DialogBody`, a serde enum by dialog kind: `Review { items: Vec<ReviewItemView{name,size,kind}>, commands: Vec<CommandView{text,warn,irreversible}>, free_before, free_after }` (items capped at 2000 with `more: usize`), `Deleting { fraction, label, command: Option<CommandStatusView> }`, `Finish { freed, pending, summary lines }`, `Manual { reason, lines }`, `QuitWarning { count, size }`, `Notice { text }`. Every text goes through `clean_name`.
- Consumes: `Session` sort and filter state; `joint_frees`; `Session::held`.

- [ ] **Step 1: Failing tests:** `sort_by_size_orders_rows_and_reuses_ids_after_resort` (ids change meaning only with the epoch); `filter_runs_in_rust_and_clears`; `filter_text_is_cut_at_200`; `a_row_names_its_kids_and_safety`; `review_body_lists_items_and_cleans_names` (newline, bidi, `<script>`); `review_items_are_capped_with_a_count`; `held_view_and_restore_by_id`; `restore_with_a_stale_held_id_is_refused`; `tray_shows_none_while_computing`; `snapshot_json_of_every_dialog_kind_serialises`.
- [ ] **Step 2: Implement.** Sort and filter state live in the bridge's view state (spec section 7) and re-list rows without bumping the epoch unless the path table changes.
- [ ] **Step 3: Update `gui-web/src/types.ts`** to mirror every new type exactly (the fake in Task 5 must satisfy it); `pnpm -C gui-web check`.
- [ ] **Step 4: Commit** `feat: bridge views for sort, filter, dialogs, tray and ToBeDeleted`.

### Task 3: Quit wiring and the native confirmation in the glue

**Files:** Modify `src/bin/maccleanup-gui/main.rs`, `glue.rs`; create `src/bin/maccleanup-gui/quit.rs`, `menu.rs`, `native.rs`; `Cargo.toml` (via `cargo add`: `signal-hook`, the dialog crate); modify `capabilities/default.json` only if a plugin needs it (the page must not get a dialog permission: the dialog is called from Rust only); `tauri.conf.json` if a plugin needs registering; commit `gen/schemas`.

**Interfaces:**

- Consumes: spec section 12 "Quit routes" and "Dock Quit"; `Session::finish_now`, `request_quit`, `should_quit`; `Bridge::handle`, `confirm_after_native`; `Outcome::AskNative`.
- Produces: `quit::wire(app: &App, shared: Shared)`: custom Quit menu item (`Cmd+Q`) and `WindowEvent::CloseRequested` (`prevent_close`) both call `request_quit`; `signal-hook` thread (`SIGINT`, `SIGTERM`, `SIGHUP`) calls it too; the app exits when `should_quit` turns true; `RunEvent::Exit` calls `finish_now` under the bridge lock, writes one "finishing" line and the `Accounting::summary` with `writeln!` (errors ignored) **once** (an `AtomicBool` guard), and cancels a running command (`killpg`) through the session. `menu::build(app)`: custom Quit, predefined Edit and Window items kept. `native::confirm(app: &AppHandle, p: &NativePrompt) -> bool` (blocking, off the main thread; default button is **Cancel**). `dispatch` handles `Outcome::AskNative`: show `native::confirm`, then `confirm_after_native(p.dialog)`; one native dialog at a time (a second `Confirm` while one is open returns `Refused("a confirmation is open")`).
- Quit-pending and job state are read and written only under the bridge lock (no second flag).

- [ ] **Step 1: Failing tests:** in the bridge/glue crate, with `tauri::test::mock_builder` (Context7 first; it also checks the real IPC argument names `cmd` and `onSnapshot`, which 2a could not check in a real window): `command_invoke_accepts_cmd_camelcase`; `confirm_for_irreversible_returns_without_running_when_native_says_no` (inject a fake `native::confirm` through a trait object); `second_confirm_while_one_is_open_is_refused`; `quit_while_a_job_runs_is_deferred`; `finish_now_is_called_once_on_exit`.
- [ ] **Step 2: Implement** `quit`, `menu`, `native`. `RunEvent::Exit` and `ExitRequested` both route to the same guarded function. Block in `Exit` until the job **reports** finished (`finish_now` already does; do not sleep for an estimate).
- [ ] **Step 3: Check by hand** with a pretend 20 s delete (a debug-only env var `MACCLEANUP_PRETEND_JOB=20` read in the glue, compiled only in debug) for: window close, Cmd+Q, menu Quit, Dock Quit, `kill -TERM`, `kill -HUP`. Record the result as a table in `docs/superpowers/specs/2026-12-01-gui-design.md` section 12.
- [ ] **Step 4: Commit** `feat: GUI quit routes, signals and native confirmation`.

### Task 4: App icon in the Dock and the window

**Files:** Modify `src/bin/maccleanup-gui/main.rs` (setup hook), `Cargo.toml` (via `cargo add`, macOS-only target table, optional through `gui`); create `src/bin/maccleanup-gui/dock.rs`; `docs/development.md` (how to regenerate the icons).

**Interfaces:** `dock::set_icon(png: &[u8])` (macOS: `NSApplication.sharedApplication.setApplicationIconImage` with an `NSImage` made from `icons/icon.png`, called from the setup hook on the main thread; other targets: no-op). `Window::set_icon` is **not** enough on macOS (window icons are not shown there); the bundle icon (`icons/icon.icns` through `bundle.icon`) covers a later `.app`.

- [ ] **Step 1: Context7** for `objc2-app-kit` (`NSApplication`, `NSImage::initWithData`) and for Tauri's setup hook thread rules. Use the same `objc2` version Tauri already pulls in (`cargo tree -i objc2 --features gui`), so there is one copy.
- [ ] **Step 2: Failing test:** `icon_png_decodes_to_1024_square` (a plain test that the embedded `include_bytes!("../../../icons/icon.png")` is a valid PNG of 1024x1024; the Dock itself is not testable).
- [ ] **Step 3: Implement** `dock.rs`; call it first thing in `setup`.
- [ ] **Step 4: Check by hand:** `cargo run --features gui --bin maccleanup-gui`, look at the Dock and Cmd+Tab; screenshot into the scratchpad; say in the report whether it showed (a screenshot of the Dock may be blocked by the OS, as in 2a).
- [ ] **Step 5: Docs:** `docs/development.md` gets the recipe: `icons/icon.svg` is the source; render PNGs at the `iconset` sizes with headless Chromium (the script used in 2a was in a scratchpad, so put the 15-line script in `scripts/make-icons.mjs` now), `iconutil -c icns`. Commit `feat: Dock icon for the GUI`.

### Task 5: Page foundation: tokens, fonts, shell, fake with the new types

**Files:** Create `gui-web/src/tokens.css` (from `mockups/mock.css`: the two themes, safety colours, type scale), `gui-web/src/fonts/` (the two OFL woff2 files + their licence texts), `gui-web/src/Shell.svelte` (sidebar with brand, nav with planned pages dimmed, gauge, theme toggle), `gui-web/src/theme.ts`; modify `App.svelte`, `transport.fake.ts`, `types.ts`, `index.html`, `vite.config.ts`; test `gui-web/tests/shell.spec.ts`.

**Interfaces:** `theme.ts`: `getTheme(): "night"|"day"`, `setTheme(t)` (persists in `localStorage`, follows `prefers-color-scheme` first time). `fakeTransport()` implements every Task 1 and 2 command over an in-memory folder so Playwright can drive sort, filter, marks, review and dialogs; `window.__fake` can open any dialog kind.

- [ ] **Step 1: Failing Playwright tests:** `theme_toggle_persists_and_sets_data_theme`; `nav_shows_explorer_and_dims_planned_pages`; `gauge_shows_free_and_pending`; `no_console_errors_and_no_csp_violations` (listen for `securitypolicyviolation`: the **real CSP** is served by the preview; Tauri adds style nonces, so also confirm styles still apply in the real window in Task 9).
- [ ] **Step 2: Port** tokens and shell; fonts are bundled (no network). Inline `style` attributes only where `style-src 'unsafe-inline'` allows; prefer classes and CSS variables set through `element.style.setProperty`.
- [ ] **Step 3: Gate** and commit `feat: page shell in the approved look`.

### Task 6: Page: Explorer list, sort, filter, marks, inspector, tray

**Files:** Create `gui-web/src/Explorer.svelte` (rewrite), `Table.svelte`, `Inspector.svelte`, `Tray.svelte`, `Stats.svelte`; modify `format.ts`; test `gui-web/tests/explorer.spec.ts`.

**Interfaces:** props from the snapshot only; actions are `transport.send(cmd)`. Selection, hover and scroll are page state (spec section 7). Hover is one store: `hoverId: string | null`; the row and the tile both read it (Task 7).

- [ ] **Step 1: Failing Playwright tests:** `sort_header_sends_set_sort_and_shows_aria_sort`; `filter_box_sends_set_filter_debounced_150ms`; `checkbox_marks_and_covered_rows_are_disabled`; `tray_appears_with_marks_and_shows_what_you_get_back`; `inspector_opens_on_select_and_shows_regen_notes`; `guarded_rows_have_no_checkbox_effect`; `hostile_names_render_as_text` (`<img src=x onerror=...>`, a newline, a bidi override; no element created, no dialog).
- [ ] **Step 2: Implement** from `mockups/mock.js` (`renderExplorerBody`, `renderInspector`, `renderTray`), but as components. `Cmd+click` toggles a mark; Space on the focused row marks; arrows move focus; Enter opens a folder; Backspace goes up. Keyboard focus is always visible.
- [ ] **Step 3: Gate** and commit `feat: Explorer list, inspector and tray`.

### Task 7: Page: treemap with nesting, tooltips, bars and the hover link

**Files:** Create `gui-web/src/Treemap.svelte`, `Bars.svelte`, `squarify.ts`, `hover.ts`; test `gui-web/tests/treemap.spec.ts`, unit test `gui-web/tests/squarify.spec.ts`.

**Interfaces:** `squarify(items: {id: string; v: number}[], x, y, w, h): Tile[]` (pure; areas sum to the box, no overlap, deterministic). `hover.ts`: `hoverId` (Svelte store). Tiles and rows carry `data-id`; both read `hoverId` and set `class:hov`.

- [ ] **Step 1: Failing tests:** `squarify_fills_the_box_without_overlap`; `squarify_keeps_order_of_equal_sizes`; `squarify_handles_zero_and_one_item`; Playwright: `hover_a_row_highlights_its_tile`; `hover_a_tile_highlights_its_row_without_scrolling_the_list` (assert `scrollTop` unchanged, and the row is visible-highlighted only when in view); `hover_clears_on_leave`; `big_tiles_nest_their_kids_and_small_ones_do_not`; `tooltip_shows_size_and_frees_and_follows_the_pointer`; `marked_tiles_are_hatched_and_keep_a_check`; `bars_toggle_keeps_selection`; `resize_redraws_the_treemap`.
- [ ] **Step 2: Implement** from `mockups/mock.js` (`squarify`, `drawTreemap`, `drawBars`, `tip`). Tile positions come from the layout code, set as CSS custom properties (`--x --y --w --h`) so the strict CSP has no inline-style problem. Layout re-runs on `ResizeObserver`, snapshot change and toggle; the settle-in motion plays once on first draw and is skipped when `snapshot.animate` is false or `prefers-reduced-motion`.
- [ ] **Step 3: Gate** and commit `feat: treemap, bars and hover link`.

### Task 8: Page: dialogs, ToBeDeleted, notices

**Files:** Create `gui-web/src/dialogs/` (`Review.svelte`, `Irreversible.svelte`, `Working.svelte`, `Finish.svelte`, `Manual.svelte`, `QuitWarning.svelte`, `Notice.svelte`, `Sheet.svelte`), `gui-web/src/Held.svelte`; modify `App.svelte`; tests `gui-web/tests/dialogs.spec.ts`, `held.spec.ts`.

**Interfaces:** `Sheet.svelte` is the grow-in container (focus trap, `aria-modal`, Escape sends `cancel`, focus starts on Cancel, Return and Space do nothing on a fresh dialog). The review's list scrolls as one list; when its last command row is inside the scroll area the page sends `commands_shown` once (`IntersectionObserver`); the primary button is disabled until then. The primary button sends `confirm`; for a `needs_y` dialog the **native** dialog appears (Task 3), and the page shows "Waiting for your answer" meanwhile. `x` ("Delete for good…") sends `to_irreversible`.

- [ ] **Step 1: Failing Playwright tests:** `review_confirm_is_disabled_until_the_last_command_is_seen`; `cancel_has_focus_and_return_does_nothing`; `escape_cancels`; `irreversible_needs_two_steps`; `working_shows_progress_and_the_command_line_and_cancel`; `finish_shows_freed_and_pending`; `quit_warning_offers_stay_and_quit_anyway`; `manual_dialog_copy_and_ran_buttons`; `tab_cannot_leave_the_dialog`; `held_page_lists_restore_delete_forever_empty_all`; `stale_dialog_id_after_replacement_does_nothing` (fake replaces the dialog under the page).
- [ ] **Step 2: Implement** from the mockup's review sheet. Copy for actions is the same word in button, progress and result ("Move", "Moving", "Moved"); errors say what happened and what to do.
- [ ] **Step 3: Gate** and commit `feat: delete-flow dialogs and ToBeDeleted page`.

### Task 9: Real-window check, CSP with real styles, CI, docs, final review

**Files:** Modify `.github/workflows/ci.yml` (only if the gate changed), `CLAUDE.md`, `README.md`, `docs/development.md`, `docs/superpowers/plans/2026-12-01-gui-roadmap.md` (2b status, owner approval date), `docs/superpowers/specs/2026-12-01-gui-design.md` (section 7 "Look": approved 2026-12-02 with the hover rule; trust-boundary bullet: decided, native confirmation).

- [ ] **Step 1: Real window.** `cargo run --features gui --bin maccleanup-gui -- <sandbox dir>` (a folder under the scratchpad with throwaway files, throwaway `HOME`): sort, filter, mark, review, move, restore, quit with held items (warning). Check the styles actually apply (Tauri may add style nonces that make browsers ignore `'unsafe-inline'`; if styles break, move to classes and CSS variables only and re-test). Record what could not be checked (no click driver for the real window).
- [ ] **Step 2: Docs.** CLAUDE.md "Design" line (GUI: built through 2b), code map entry for `src/bridge/*` new files and `src/bin/maccleanup-gui/*`; `docs/development.md` (build and run the GUI, regenerate icons, the native-confirm rule); `docs/safety.md` (irreversible steps confirmed natively in the GUI); `docs/known-limits.md` (what 2b leaves: Dock Quit can hold the window frozen; Force Quit cannot be held).
- [ ] **Step 3: Final review.** Run the SDD whole-branch review (`references/final-review.md`) on the most capable model, with the Review Focus above as its lens; fix its one wave.
- [ ] **Step 4: Ask the owner** whether to push `gui` to `upstream` for the first CI run (outward-facing: do not push without asking). Commit `docs: GUI phase 2b`.

---

## Self-review

- Spec coverage (roadmap Phase 2 items 4 to 6): quit (Task 3), Explorer columns, sort, filter, marks, totals, details (Tasks 2 and 6), treemap with nesting, tooltips, bars and CSP check (Tasks 7 and 9), review, irreversible, working, finish, manual, quit-warning dialogs with consent rules (Tasks 1, 2, 8), ToBeDeleted (Tasks 2, 8), flags (`--no-animation` reaches the page through `animate`, Task 2). Owner's hover rule: Task 7. Icon: Task 4. Spec section 7's open consent question: ruled in Global Constraints, built in Tasks 1 and 3.
- Names used across tasks match: `Outcome`, `NativePrompt`, `confirm_after_native`, `hoverId`, `animate`, `TrayView`.
- Not in 2b (phase 3): Home, the shared list pages (Caches & Projects, Runtimes, Uninstall, Leftovers), Docker, Time Machine, confetti, parity pass.
