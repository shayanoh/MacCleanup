# GUI roadmap (all phases)

Spec: `docs/superpowers/specs/2026-12-01-gui-design.md`. Each phase gets its
own detailed plan, written when the one before it is done, because it builds on
interfaces that do not exist yet. This file fixes order, content and gates.

> Decided 2026-12-02 for the Docker page: one tab per section, each with its own
> list and graph, as on Caches & Projects.

## Requirements the owner asked to keep in view

1. `--features gui` installs **both** `maccleanup` and `maccleanup-gui`.
2. `README.md` explains getting them from GitHub releases, with
   `cargo install`, and by building and running from source (phase 4).

## Phase 0: packaging and quit spike (done)

Results in spec section 12. Branch `spike/gui-packaging`.

## Phase 1: session core (done)

`2026-12-01-gui-phase1-session-core.md`. On `main`, releasable at every commit.

Left from its review and build, to handle in phase 2 or later:

- `Session` fields are still `pub` (tests and drawing read them). The GUI
  bridge changes state only through methods.
- The bridge captures `dialog_id` when the click happens, not when it is
  handled (the TUI passes the current id, so its stale-id check does nothing).
- `toggle_target` trusts the `Page` it is given; the bridge passes the page it
  shows.
- A marked file whose size a command changed is re-sized after the set-wise
  figure was recalculated; the figure can lag until the next mark change.
- `BrowseState` keeps its sort and cursor in the session; list sort and folds
  are in the session too (one front end per session).

## Phase 2: window, Explorer and the delete flow (on branch `gui`)

Why (owner, 2026-12-02): nicer visuals, mouse-first use, and an experiment. So
the look is the point (mockup gate stays), the branch is only merged if the
result is better than the TUI, and the TUI must never lose anything for it.

Split in two plans, because the mockup gate decides what 2b builds:

- **2a** (`2026-12-02-gui-phase2a-skeleton-bridge.md`): items 1 to 3 below,
  plus the Phase 1 leftovers that change the bridge (pub fields, `dialog_id`
  captured at handling time, `f` keeping "commands shown", read-only
  `manifest.lock`). Ends at the owner's mockup approval.
- **2b** (written after the gate): items 4 to 6.

2a status (2026-12-02): tasks 1 to 8 are built. Tasks 1 to 3 are on `main`; 4 to 8
are on branch `gui` (not pushed). The mockups are in `gui-web/mockups/`
(`open gui-web/mockups/index.html`; `?theme=day`, `#caches-marked`, `#review`
show other states). **Look approved 2026-12-02** (one change: hovering a list row highlights its treemap tile and the reverse; plus an app icon). Plan 2b: `2026-12-02-gui-phase2b-explorer-dialogs-quit.md`. Layout
differs from the TUI on purpose: treemap above the list, an inspector on the
right, and a selection tray that shows the space you would get back.

1. Skeleton from spec section 12: feature, `[[bin]]`, `include`, `build.rs`,
   Tauri config, capabilities, committed `gui-web/dist` and `gen/schemas`.
   CI on this branch builds with `--features gui` from here on, so the first
   Apple Silicon GUI build and stale committed files show up early.
2. **Gate: the owner approves clickable mockups** (Explorer with graph, one
   list page, the review dialog, light and/or dark) before any real page.
3. Bridge: view snapshots over a channel, ids checked against session state,
   a TypeScript transport interface with a fake for Playwright.
2b status (2026-12-02): items 3 to 6 are built (Explorer, treemap and bars,
inspector, dialogs, ToBeDeleted, quit routes, Dock icon). On the owner's word
("merge back to main when you're done") `gui` is merged into `main` now, as an
experimental app built from source; this replaces "only merged if the result is
better" and "merge `gui` in phase 4". The branch is deleted; work continues
on `main`. Not checked by hand yet: clicking the
alert's buttons in the real window, the Dock icon, Cmd+Q, the close button and
Dock Quit.

4. Quit wiring: custom Quit item, **Edit and Window menus kept**, close
   button, signals, `finish_now()` inside `RunEvent::Exit` (decision A), one
   "finishing" line, the summary printed once and only with `writeln!`; one
   lock for quit-pending and job state.
5. Explorer: columns, sort, filter, marks, totals, details; treemap with
   nesting and tooltips, bars. Check the CSP with the real styles.
6. Review, irreversible, working, finish, manual and quit-warning dialogs
   with the consent rules; ToBeDeleted; flags.

## Phase 3: the other pages

From the 2b final review: before the page can mark commands, the native
question must show the command lines and their force state, or
`confirm_after_native` must refuse when the review changed since the question
(`toggle_force` keeps the dialog id).

Split in four (owner agreed 2026-12-02); only Docker and Home get new mockups.

- **3a** (built 2026-12-02): the native-question fix, no "Reload" menu, and the
  shared list page (Caches & Projects, Runtimes, Uninstall, Leftovers).
- **3b** (built 2026-12-02): Docker (one tab per section; the VM disk is a strip
  above the tabs) and the file browser. Design: `../specs/2026-12-02-gui-phase3b-docker-design.md`.
- **3c** (built 2026-12-03): Time Machine and Home. Design:
  `../specs/2026-12-03-gui-phase3c-home-timemachine-design.md`.
- **3d** (built 2026-12-03; design `../specs/2026-12-03-gui-phase3d-parity-design.md`): confetti and the rest of the motion; reduced motion; a parity pass
  against `docs/features.md` and `docs/keys.md` (the Explorer's pinned and
  hideable graph was done on 2026-12-03, ahead of the rest).

TUI changes made on `main` meanwhile are brought over.

## Phase 4: CI, release and docs

Built 2026-12-03 (design `../specs/2026-12-03-gui-phase4-release-design.md`).
The unused-`signal-hook` warning did not appear in any build, so nothing was
changed for it.

1. CI `verify`: pnpm build, front-end checks and Playwright; clippy and tests
   with and without `--features gui`; rebuilt `gui-web/dist` and `gen/schemas`
   must equal the committed ones; unpack the crate and, on Rust 1.95 with
   `Cargo.lock` and `target/` deleted, install with `--features gui` and check
   that **both** programs exist; a default install compiles no Tauri crate.
2. Release: `maccleanup-gui-vX.Y.Z-<target>.zip` plus `.sha256` for both
   targets (first time the GUI is built for Apple Silicon); existing
   `tar.gz` files unchanged.
3. Silence the unused-`signal-hook` warning; licence notice for the web
   runtime shipped in `dist`.
4. `README.md`, "Install", one subsection per way, each command run before it
   is written:
   - **GitHub releases:** which file is which (`tar.gz` = terminal app, `zip`
     = GUI, per architecture), checking the `.sha256`, removing the quarantine
     flag from both, running them from a terminal.
   - **cargo install:** `cargo install maccleanup` (terminal app only) and
     `cargo install maccleanup --features gui` (both).
   - **From source:** `cargo run --release`;
     `cargo run --release --features gui --bin maccleanup-gui`;
     `cargo install --path . --features gui`; no Node needed unless the front
     end changes, and then `cd gui-web && pnpm install && pnpm build`.
5. `CLAUDE.md` (commands, code map, parity rule, release step 6 now expects
   two `tar.gz`, two `zip` and four `.sha256`), `docs/`, `CHANGELOG.md`.
