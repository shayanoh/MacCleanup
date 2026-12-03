# GUI phase 3d (motion and parity) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Close the desktop app's gaps next to the terminal app, add confetti, and prove motion can be switched off.

**Architecture:** Small additions to the bridge snapshot (`explorer.detail`, `explorer.total_size`, `deleting` figures) with shared logic moved out of the terminal UI; everything else is page code.

**Tech Stack:** Rust (`bridge/`), Svelte 5, Playwright. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-03-gui-phase3d-parity-design.md`

## Global Constraints

- The page names things only by ids; no `{@html}`; no shortcut confirms, deletes or marks.
- `types.ts` and `transport.fake.ts` change with the bridge shapes.
- Playwright runs against built `gui-web/dist` (`pnpm build` first), `--workers=3`; `dist` is committed.
- TDD: every test is seen failing first. Terminal screens do not change.
- Each task commits with its CHANGELOG line under Unreleased.

## Review Focus

- A shortcut while a dialog is open or while typing in a filter box: nothing but the filter's own editing happens.
- `Cmd+digit` pressed repeatedly or on the page already shown: reads nothing again.
- A selected Explorer row that is moved away or filtered out: the details close, no stale figures.
- Confetti over the finish window: Done stays clickable at once; no confetti with reduce motion.
- A narrow window (900×600): the longer badge and the new totals do not push anything off screen.

---

### Task 1: Sidebar order, badge count, keyboard shortcuts

**Files:** Modify `gui-web/src/App.svelte`; Create `gui-web/src/keys.ts`; Test `gui-web/tests/keys.spec.ts`.

**Interfaces:** Produces `shortcut(event, snapshot): Command | "filter" | null` in `keys.ts`.

- [ ] Tests: sidebar button texts are in the order Home, Explorer, Leftovers, Uninstall, Caches & Projects, Docker, Time Machine, Runtimes, To Be Deleted; `Meta+6` sends `{type:"show",page:"docker"}`, `Meta+9` `tobedeleted`; `Meta+d` sends `open_review` only when `tray.marked > 0`; `Meta+r` in the Explorer sends `{type:"rescan",all:false}`, `Shift+Meta+r` `all:true`, `Meta+r` on Home `all:true`; `Meta+f` focuses the textbox "Filter"; with a dialog open none sends anything; `Meta+6` typed in the filter box still changes page; badge reads `2 · 8.0 GB` with two held items.
- [ ] Run `pnpm build && pnpm exec playwright test keys`; Expected: FAIL.
- [ ] Implement: reorder `nav`, drop the unused `null` page support, `<svelte:window onkeydown>` calling `shortcut`; handled events call `preventDefault`.
- [ ] Run again; Expected: PASS. Commit `feat(gui): the terminal's page order, and keyboard shortcuts`.

### Task 2: Explorer details and totals

**Files:** Modify `src/scan.rs`, `src/app.rs`, `src/bridge/{mod.rs,lists.rs,snapshot.rs}`, `gui-web/src/{Explorer.svelte,Browse.svelte,ListInspector.svelte,types.ts,transport.fake.ts}`; Create `gui-web/src/SpaceFigures.svelte`; Tests in `src/bridge/mod.rs`, `gui-web/tests/explorer.spec.ts`.

**Interfaces:** Produces `scan::row_space(row: &Row) -> Option<(Space, bool)>` (moved from `App::detail_for`; `bool` = complete); `ExplorerView.detail: Option<ExplorerDetail>` with `ExplorerDetail { key: String, frees_now: u64, snapshots: u64, shared_outside: u64, shared_inside: u64, saved: u64, complete: bool }`; `Command::Inspect { id }` accepted on the Explorer with a row id.

- [ ] Rust tests: `inspecting_an_explorer_row_says_where_its_space_goes` (a sandbox folder and a file: `detail.key` equals the row's key, `complete`), `an_inspected_row_that_left_the_list_has_no_details` (filter it out → `None`), `inspecting_an_unknown_explorer_id_is_refused`.
- [ ] Run `cargo test --features gui bridge`; Expected: FAIL to compile.
- [ ] Implement. Page test: selecting a row sends `{type:"inspect",id}`, deselecting sends `{type:"inspect",id:null}`; with `detail` pushed the inspector shows "Frees now", "Held by snapshots", "Shared elsewhere, stays", "Shared inside", "Saved by cloning", and "Still scanning" when not complete; a detail for another key is not shown; stats show `3 items` and the summed size; while scanning "Scanning… 1200 files"; an Explorer bar row has a `title` containing its name and "on disk".
- [ ] Run Playwright; FAIL, implement (`SpaceFigures.svelte` shared with `ListInspector`), PASS. Commit `feat(gui): the Explorer says where the space would go`.

### Task 3: The Working window and the quit warning

**Files:** Modify `src/catalog/command.rs`, `src/ui/dialogs.rs`, `src/bridge/dialogs.rs`, `gui-web/src/{Dialog.svelte,types.ts}`; Tests `src/bridge/dialogs.rs`, `gui-web/tests/dialogs.spec.ts`.

**Interfaces:** Produces `catalog::lock_hint(line: &str) -> Option<&'static str>`; `DialogBody::Deleting` gains `running: Option<String>` (`fmt::duration` of the command's elapsed time) and `hint: Option<&'static str>`.

- [ ] Rust test: a command whose last line is `Cache is currently in-use, waiting for other uv processes` gives `phase == "command"`, `running.is_some()`, `hint.is_some()`; a move gives both `None`. Run; FAIL; implement; PASS.
- [ ] Page tests: the command phase shows "command 1 of 2", "running for 12s" and the hint; the quit warning has a button "Show “To Be Deleted”" sending `{type:"cancel"}` then `{type:"show",page:"tobedeleted"}`. FAIL, implement, PASS. Commit `feat(gui): the Working window and quit warning say what the terminal's do`.

### Task 4: Confetti and motion switched off

**Files:** Create `gui-web/src/{motion.ts,Confetti.svelte}`; Modify `Dialog.svelte`, `App.svelte`, `Explorer.svelte`, `Browse.svelte`, `app.css`; Test `gui-web/tests/motion.spec.ts`.

**Interfaces:** Produces `motionOff(animate: boolean): boolean` (`!animate || prefers-reduced-motion`).

- [ ] Tests: the finish dialog has `[data-confetti]` with 60 pieces, `aria-hidden="true"`, and Done can be clicked at once; no `[data-confetti]` with `animate:false`, and none with `emulateMedia({reducedMotion:"reduce"})`; in both cases opening a folder and the finish dialog leaves `document.getAnimations().length === 0`; other dialogs have no confetti.
- [ ] FAIL; implement (CSS keyframes, per-piece `left`, delay, duration and colour from the index; ends within 8 s); PASS. Commit `feat(gui): confetti in the finish window`.

### Task 5: Documents and whole check

- [ ] `docs/keys.md` gains "Desktop app" (shortcuts, row keys Space, Enter, `i`, Backspace, arrows); `docs/features.md` Motion and Explorer lines; `docs/known-limits.md` gap 11 and that files over the list cap cannot be inspected; roadmap 3d built; `CLAUDE.md` GUI paragraph; `README.md` if it says what is missing.
- [ ] `cargo fmt --check`, clippy with and without `--features gui`, `cargo test --features gui`, `cd gui-web && pnpm check && pnpm format:check && pnpm build && pnpm exec playwright test --workers=3` (and `--browser webkit`), smoke_pty. Expected: all clean. Commit.
