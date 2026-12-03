# MacCleanup GUI: design

Status: approved by the owner on 2026-12-01, including every (proposal).

Marking: **(decided)** is the owner's decision; **(proposal)** is the author's
call, open to correction.

## 1. Intent

An experiment: a beautiful, animated desktop version of MacCleanup that meets
the same bar as the TUI, in a normal desktop window (decided). It may later get
helper features the TUI does not have (decided).

## 2. Goals, non-goals, anti-goals

Goals:

- Every TUI page, with matching content and behaviour (decided).
- Feels like a desktop app: lists with column headers, full mouse support, and
  every graphical and animated feature of the TUI (decided).
- A second binary, `maccleanup-gui`, built with `--features gui`, with the same
  version and releases as the TUI (decided).
- A separate zip for it in each GitHub release (decided).

Non-goals: an app bundle, signing or notarization (decided); the App Store;
GUI-only helper features (later); other operating systems; native AppKit
controls (the lists are HTML, styled to feel native).

Anti-goals (any of these is a failure, even if the GUI looks good):

- A safety rule that exists twice, or that only one front end enforces.
- A TUI that behaves differently because of the refactor.
- `cargo install maccleanup` (no features) compiling GUI dependencies or
  needing Node.

## 3. Constraints

- Started from a terminal, so `PATH` and Full Disk Access come from it
  (decided). No environment probing is added.
- `cargo install maccleanup --features gui` must work with only Rust and
  Apple's command-line tools: no Node, no tauri-cli.
- All rules in `CLAUDE.md` (safety, accounting, responsiveness) apply to the
  GUI too.
- Library APIs are checked against current docs before use.

## 4. Approaches

Sharing logic:

| Approach | Trade-off |
|---|---|
| A. GUI drives `App::update(Action)` | Little refactoring, but actions are in terminal terms (cells, rows, cursor, one filter keystroke at a time). |
| **B. UI-free core, view state per front end** | **Chosen (decided).** Clean for the GUI, rules exist once; the working TUI must be refactored. |
| C. GUI on the scanner and jobs directly | Copies the safety rules. Rejected. |

Toolkit:

| Approach | Trade-off |
|---|---|
| **Tauri 2 + web front end** | **Chosen (decided).** Good for graphs and animation, testable in a browser; not native controls. |
| wry + tao | Fewer files, but messaging and window plumbing are ours to write. |
| Dioxus | Reports of assets failing to load without its `dx` tool. |
| egui, gpui, Slint, iced | Not web; not researched in depth. |

## 5. Step 0: packaging spike (throwaway)

Nothing else starts until this passes. A hello window behind `--features gui`
with a built web front end, then `cargo package --features gui`, then
`cargo install --path <unpacked .crate> --features gui --root <scratch>`.
It answers:

1. Does the installed binary show the embedded page? (`gui` must enable
   `tauri/custom-protocol`, or Tauri is in development mode.)
2. Are the built web files in the `.crate`? Cargo skips git-ignored files
   unless `include` lists them. `include` replaces `exclude` and the git-ignore
   rules, so it must name everything the crate needs: `src/`, `build.rs`,
   `Cargo.toml`'s companions (`README.md`, `LICENSE`), `tauri.conf.json`,
   `capabilities/`, icons and `gui-web/dist/`. Check with
   `cargo package --list`. (Answered in section
   12: they must be committed.)
3. Does `cargo package` accept the result from a clean checkout with `dist/`
   built, without `--allow-dirty` (what CI's `cargo publish` does)? This covers
   ignored-but-included files and whatever `tauri-build` generates; a build
   script that changes the source folder fails verification.
4. Do Cmd+Q, the menu's Quit, Dock → Quit, closing the window, Ctrl-C and
   closing the terminal all reach our code, so that a quit can be deferred?
   (Third-party reports, e.g. tauri-apps/tauri#13778, say macOS Cmd+Q and Dock
   Quit can skip `ExitRequested`.)
5. Does a TUI-only build stay free of Tauri crates (`cargo tree`)?

If 1-3 cannot be made to work, come back to this design.

## 6. Phase 1: the UI-free core

A new module `src/session/` (not `core`, which clashes with Rust's `core`
crate). It must not use `ratatui`, `tauri`, `ui`, `input` or `glyphs`; a test
checks this. The TUI behaves exactly as before. This phase ships on its own,
in small steps, with all tests and `scripts/smoke_pty.py` passing after each.

**The session owns** what is true whichever front end looks: scanner, policy,
holding, runner, accounting and free space; `marks`, `tool_marks` and every
marking rule (including Docker, snapshots, apps and vendor folders); the lists
(`Targets`, Docker data and facts, snapshots, held items, file browser data);
discovery, background builds, set-wise space; delete and command jobs, tree
refresh after them; and the dialog state machine (quit warning, review,
irreversible, delete forever, working, finish, manual commands, notice).

**Each front end owns** current page and folder, selection and scrolling,
filter text, sort, folds, graph mode and size, hover, layout, animations.

**Interface** (shapes, not final signatures):

- Items are addressed by identity (path or id), never by cursor position.
  `toggle_mark(key)` returns what happened, including why it refused.
- `poll()` replaces the logic part of `on_tick` and returns what changed, so a
  view can repair its state (for example when the folder it shows is gone).
- A front end declares which page it is showing. Today lazy discovery and
  periodic rebuilds depend on `App::screen`.
- Shared pure functions stay shared: row sorting, `Targets::lines`, the filter
  query, treemap layout. `tidy_command` moves out of `ui`.

**Safety gates move into the session**, and fail closed:

1. *Commands seen.* A review with commands cannot be confirmed until the view
   reports that the last one was shown. The default is "not seen". Today the
   session works this out from terminal rows, and treats "no frame drawn" as
   seen; that goes.
2. *Explicit consent.* `confirm` takes how it was given: the default key
   (Enter) or an explicit act (`y` in the TUI). The session refuses the default
   for reviews that need `y`, for irreversible and for delete-forever
   dialogs. Today only `input.rs` enforces this.
3. *The right dialog.* Each dialog has an id and `confirm` names it, so a late
   click cannot confirm a newer one.
4. *Quitting.* `request_quit` stays the only way out.

`too_small` stays a TUI input rule. (proposal: the GUI enforces a minimum
window size instead.)

**Two processes (decided, new work).** `Holding` guards its manifest with an
in-process mutex only, so a TUI and a GUI running together can lose entries.
Add a file lock around each manifest read-modify-write.

## 7. The GUI

### Layout in the repository

- `src/bin/maccleanup-gui/`: start-up, command-line flags, the bridge.
- `gui-web/`: the front end. (proposal: Svelte, TypeScript, Vite, pnpm;
  Svelte has transitions built in.) No `Cargo.toml` inside it, or Cargo would
  leave it out of the crate.
- `tauri.conf.json`, `capabilities/`, icons at the package root.
- Committed generated files (spike, section 12): `gui-web/dist/` and
  `gen/schemas/`. `Cargo.toml`'s `include` list replaces `exclude`.
- `Cargo.toml`: `tauri` and the build-dependency `tauri-build` are both
  optional; feature
  `gui = ["dep:tauri", "dep:tauri-build", "tauri/custom-protocol",
  "dep:signal-hook"]`, a
  `[[bin]]` with `required-features = ["gui"]`, and
  `default-run = "maccleanup"`. Dependencies are added with `cargo add`.
- `build.rs` does its work only under `#[cfg(feature = "gui")]`. If
  `gui-web/dist/index.html` is missing (it is committed, so only if deleted),
  it fails with "build gui-web first" instead of a macro error.
- Developer loop: `gui` always means production mode, so there is no dev
  server or hot reload in the real window. Iterate in a browser against the
  fake transport (section 8), then rebuild `dist/`.

### The bridge

- The scan tree never leaves Rust. The page receives view snapshots: only the
  current page's data, long lists in windows, sent through a Tauri channel only
  when changed. (proposal: at most 10 per second; animation runs in the page.)
- The bridge holds the GUI's view state (current folder, sort, filter, folds)
  so that filtering and sorting stay in Rust. Selection, scrolling, hover and
  animation live in the page.
- Nothing slow runs on the window thread.
- **The page is a trust boundary.** It can only name items the session listed
  (ids checked against current state); it never sends a path or command to be
  acted on. No shell or filesystem plugins; only our own commands are allowed.
  No remote content and a strict content security policy. File names are
  untrusted text: never inserted as HTML (no `{@html}`).
- **A page can claim consent** (review finding, 2026-12-02). `explicit` and
  "the last command was shown" are the page's own statements, and the bridge
  cannot tell a click from a script. While no command opens a review (phase
  2a) a page can only confirm a quit warning. Before 2b adds one, decide
  whether irreversible steps (`x`, delete forever) must be confirmed from Rust
  with a native dialog, so that a compromised page cannot delete for good.

### Behaviour

- All pages: Home, Explorer, Leftovers, Uninstall, Caches & Projects, Docker
  (including the file browser), Time Machine, Runtimes, ToBeDeleted; the
  Full Disk Access warning; the same notices and progress.
- Treemap with nesting, tooltips and click-to-select; bar graph; free-space
  gauge; grow-in dialogs; confetti; scrollbars; position and totals lines.
- Desktop conventions (proposal): native menu bar, sortable column headers,
  checkboxes for marks, context menus, keyboard shortcuts (Cmd+digit for the
  pages in sidebar order). `--no-animation` and the system's "reduce motion"
  setting turn animation off.
- Review: the last command being scrolled into view reports "seen". The
  confirm button for anything needing consent is never the default button and
  never has initial focus; Return and Space on a freshly opened dialog do
  nothing.
- Flags (proposal): `[PATH]`, `--holding-dir`, `--no-animation`; not
  `--ascii`.
- Quit: closing the window, Cmd+Q, the menu, Ctrl-C, `SIGTERM` and `SIGHUP`
  (terminal closed) all call `request_quit`. A running delete finishes first;
  a running command is cancelled, as today. The session summary is printed to
  the terminal.
- Errors at start-up print a message and exit with the TUI's exit code.

### Look

Approved on 2026-12-02 from the clickable mockups in `gui-web/mockups/`
(treemap above the list, an inspector on the right, a selection tray showing
the space you would get back, night and day themes). Added at approval:
hovering a list row highlights its treemap tile and the reverse, without
scrolling; and an app icon, used for the Dock and later the app bundle.

Decided while building (2b): the page is not trusted. It names things only by
ids from the last snapshot and sends no path or command text; whatever needs
`y` in the TUI is confirmed in a native alert opened from Rust, the only place
`Consent::Explicit` is given; the page has no dialog permission. The command
handler is `async`, because a blocking alert on the main thread freezes the
app (found in the real window; the tests use a fake asker).

### Parity (decided)

The TUI and GUI always match. Once the GUI has all pages, a change to a page
lands in both front ends in the same commit, like the Explorer-parity rule.
GUI-only helper features are the one exception (section 1). While the GUI is
being built on its branch, TUI changes made on `main` are brought into the GUI
before it is merged.

## 8. Testing

- Session: unit tests for every gate in section 6 (each one a test that the
  refusal happens), with sandboxes and `FakeRunner`. Existing `App` tests move
  with the logic.
- TUI: `tests/render.rs`, `cli_smoke.rs`, `smoke_pty.py` keep passing.
- Bridge: Rust tests for snapshots, id validation and the commands.
- Front end: the page talks to one transport interface; Playwright tests run it
  in a browser against a fake one, including the dialog consent rules. The
  browser is not the Mac's web view, so each page also gets a manual check in
  the real app.
- Real tool commands are never run in tests.

## 9. Release

- (decided) `--features gui` installs **both** `maccleanup` and
  `maccleanup-gui`. CI checks this on the unpacked crate.
- (decided) `README.md` explains how to get both programs three ways: GitHub
  release downloads, `cargo install`, and building and running from source.
- Same tag and version. Existing `tar.gz` files are unchanged. Added:
  `maccleanup-gui-vX.Y.Z-<target>.zip` for both targets, each with a
  `.sha256`, holding the binary, `LICENSE` and `README.md`.
- `verify` rebuilds the web files and the GUI and fails if `gui-web/dist/` or
  `gen/schemas/` then differ from what is committed (they go stale after a
  front-end change or a Tauri update). It also installs the unpacked crate
  fresh, without `--locked`.
- `verify` also builds and tests the front end, and runs clippy and tests with
  `--features gui` as well as without (default features would leave the GUI
  unchecked). It checks that `cargo package --list` has the web files, and that
  the unpacked crate installs with `--features gui`.
- `build` and `publish` need no Node: the web files are committed.
- Update `CLAUDE.md` (release step 6 expects two `tar.gz` and two `.sha256`),
  `README.md`, `docs/` and `CHANGELOG.md`.
- The zipped binaries are unsigned, like today's TUI downloads; a browser
  download may be blocked by Gatekeeper. The README says so.

## 10. Order of work

0. Spike (section 5).
1. Session core and file lock. Merges to `main`; releasable.
2. GUI shell, mockup approval, then Explorer with graph, review, delete,
   finish, ToBeDeleted, quitting.
3. Home, the four list pages, Docker and file browser, Time Machine.
4. CI, release, docs.

(proposal) Phases 2-4 happen on a `gui` branch, merged when all pages work, so
no release ships a half-built `gui` feature. Each phase gets its own plan.
(Replaced by the owner after Phase 2: `gui` was merged into `main` and deleted;
the app is marked experimental. Since phase 4, releases after 0.10.0 also ship
the desktop zip.)

## 11. Left to the builder

Module split inside `session`, exact signatures, snapshot types, the front
end's component structure, list virtualisation, and how treemap rectangles
reach the page (reusing `treemap.rs`).

## 12. Spike results (2026-12-01)

Code: branch `spike/gui-packaging` (throwaway; removed after the spike, last
commit `31f7934`). Versions: tauri 2.13.0,
tauri-build 2.8.0, signal-hook 0.4.6, Svelte 5.59.2, Vite 8.4.0,
@tauri-apps/api 2.13.0, rustc 1.100.1 (the 1.95 minimum was not built).
Where this section differs from sections 5, 7 or 9, this section is right.

| Question | Answer |
|---|---|
| 1. Installed binary shows the embedded page | Yes: it reported `tauri://localhost/`, and the command call worked under the strict CSP. |
| 2. Web files in the `.crate` | Yes, but only when **committed**. Ignored files listed in `include` stop `cargo package` as uncommitted. |
| 3. `cargo package` without `--allow-dirty` | Yes, after also **committing `gen/schemas/`**. Otherwise verification fails: "Source directory was modified by build.rs" (`tauri-build` 2.8.0 has no switch for it). |
| 4. Every quit can be deferred | **Not through Tauri's or tao's API**, see below. Other routes are untested. |
| 5. TUI-only build free of GUI crates | Yes: no tauri/wry/tao compiled, only `maccleanup` installed. `signal-hook` 0.3 was already there through `crossterm`. |

Crate 406576 bytes (88 files). `cargo install --features gui --locked` with no
Node, npm or pnpm on `PATH`: 267 s; `maccleanup` 4.7 MB, `maccleanup-gui`
10.8 MB. The run without `--locked` passed but reused that build's artifacts,
so it says little about newer dependency versions. A missing `dist/` fails with
"build gui-web first".

Working `Cargo.toml`:

```toml
default-run = "maccleanup"
include = [
    "/src", "/tests", "/build.rs", "/tauri.conf.json", "/capabilities",
    "/icons", "/gen/schemas", "/gui-web/dist", "/README.md", "/CHANGELOG.md",
    "/LICENSE",
]

[features]
gui = ["dep:tauri", "dep:tauri-build", "tauri/custom-protocol", "dep:signal-hook"]

[[bin]]
name = "maccleanup-gui"
path = "src/bin/maccleanup-gui/main.rs"
required-features = ["gui"]
```

`tauri.conf.json`: `identifier`, `build.frontendDist = "gui-web/dist"`, no
`devUrl`, `bundle.active = false` with `bundle.icon = ["icons/icon.png"]`, CSP
`default-src 'self'; connect-src ipc: http://ipc.localhost; style-src 'self' 'unsafe-inline'`.
Capability: window `main`, `core:default`.

### Quit routes (with a pretend 20 s job)

| Route | Deferred? | How it arrives |
|---|---|---|
| Window close button | yes | `WindowEvent::CloseRequested` + `prevent_close` |
| Cmd+Q, menu Quit (**custom** menu item) | yes | menu event |
| Ctrl-C, closing the terminal tab, `SIGTERM` | yes | signal-hook thread |
| Cmd+Q with Tauri's predefined Quit item | **no** | only `RunEvent::Exit` |
| Dock Quit | **no** | only `RunEvent::Exit` |
| Blocking inside `RunEvent::Exit`, via Dock Quit | **held** the process for the 15 s left | |

Signals were also sent twice each, and `SIGHUP` with stderr closed: all
deferred. The reason for the two failures: the predefined item sends
`terminate:` (muda 0.22.0), and tao 0.38.0 implements only
`applicationWillTerminate`, which cannot cancel.

Consequences:

- The menu uses a custom Quit item, and **keeps the predefined Edit and Window
  items** (the spike's menu dropped them; Cmd+C/V/A in the web view need Edit).
- After `terminate:`, the code after `run_return` never runs. The session
  summary and accounting must be finished inside `RunEvent::Exit`. That event
  also fires on a normal exit, so nothing may be printed twice.
- When the `RunEvent::Exit` handler returns, every other thread dies at once:
  in the Dock-wait log the job thread was cut off in the middle of a write.
  A hold must wait for the job to **report** it is finished (join or condition
  variable), not sleep for an estimate. `Holding::write_manifest` is safe
  (temp file, then rename); other writes may not be.
- Running commands have their own process group, so a `terminate:` quit would
  leave `docker`, `uv`, ... running unwatched. "A running command is cancelled"
  (section 7) is true only if that path sends `killpg` itself.
- No `println!`/`eprintln!` on any quit path: they panic when the terminal is
  gone, and a panic inside the app's event callback aborts. The spike tested
  only `writeln!` with the error ignored; the TUI's summary code is not reused
  as it is.
- Quit-pending and job state need one lock or one thread (the spike's version
  has a harmless race that phase 2 must not copy).
- The CSP result is narrow: the test page had no inline `<style>`. Tauri adds
  nonces or hashes to `style-src` when it finds styles, which makes browsers
  ignore `'unsafe-inline'`. Check this with the treemap and tooltips.
- Not tested: logout and shutdown; a hold longer than 15 s; how the frozen
  window looks to macOS over minutes. Force Quit cannot be held by anyone.

### If a quit does interrupt work

- **A move:** the manifest entry is written before the rename, so at worst a
  stale entry is left, which can be deleted. No untracked data.
- **A permanent delete:** the entry is removed only after the tree is gone, so
  a half-emptied item stays listed with its old size. Deleting it again
  finishes the job; restoring it brings back only what is left.
- **A tool command:** it keeps running unwatched, and the commands after it do
  not start.
- **The password batch:** not analysed. `osascript` is a separate program that
  moves and then changes the owner; treat its state after a kill as unknown.

### Dock Quit (decided by the owner: A)

A quit that cannot be cancelled is **held in `RunEvent::Exit`** until the work
is safe. The second spike (`applicationShouldTerminate:`) is not done.

On that path the session: cancels a running command (`killpg`) and drops the
commands not yet started; lets the running move or permanent delete finish and
waits until the job **reports** it has finished; records accounting; then the
app prints the summary and returns. The window is frozen meanwhile and cannot
show progress, so the app writes one line to the terminal saying it is
finishing. A password prompt that is open stays open (`osascript` is its own
program) and the hold waits for it. Accepted limits: holds longer than 15 s,
logout and shutdown are untested; Force Quit cannot be held.
