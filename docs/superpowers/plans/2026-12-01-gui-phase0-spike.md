# GUI Phase 0 (packaging and quit spike) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Prove, with throwaway code, that a Tauri GUI can ship through `cargo install maccleanup --features gui` and that quitting can be deferred; record the answers in the spec.

**Architecture:** A hello window in this package on a branch `spike/gui-packaging` (git worktree), never merged. The page calls one Rust command that reports its URL, so "the embedded page loaded" is checked from output, not by eye. The only thing that reaches `main` is a "Spike results" section in the spec.

**Tech Stack:** Rust 2024 (MSRV 1.95), Tauri 2 + tauri-build 2, signal-hook, Svelte + TypeScript + Vite, pnpm.

**Spec:** `docs/superpowers/specs/2026-12-01-gui-design.md` (section 5; also 3, 7)

## Global Constraints

- `cargo install maccleanup --features gui` works with only Rust and Apple's command-line tools: no Node, no tauri-cli.
- `cargo install maccleanup` (no features) compiles no GUI dependency, including `tauri-build`, and needs no Node.
- Features: `gui = ["dep:tauri", "dep:tauri-build", "tauri/custom-protocol", "dep:signal-hook"]` (signal-hook is this plan's addition).
- Add dependencies only with `cargo add` / `pnpm add`. `[features]`, `[[bin]]`, `default-run` and `include` have no cargo command: edit them by hand and say so.
- Check Tauri, signal-hook, Vite and Svelte APIs with context7 before writing code against them.
- Format Rust with `cargo fmt`, TypeScript with `prettier -w`.
- Publish nothing (`cargo package` only, never `cargo publish`). Never use `--allow-dirty` in the packaging check.
- All output outside the worktree goes to the session scratchpad (`$S` below).

## Review Focus

- Dock → Quit (and, by the same mechanism, logout) while a job runs: expected to be deferred; reports say Tauri may not allow it. Record what really happens.
- The terminal closes (`SIGHUP`) and the app then writes to it: it must not panic. `println!`/`eprintln!` panic on a failed write; use `writeln!` and ignore the error.
- A second quit request, or a second Ctrl-C, while one is deferred: no crash, no early exit.
- A fresh clone with no built web files and `--features gui`: a clear "build gui-web first" error.
- `cargo install` without `--locked` resolves newer dependencies: the packaged crate must build both ways on Rust 1.95 or later.

---

### Task 1: Hello window behind `--features gui`

**Files (all in the worktree):**
- Create: `build.rs`, `tauri.conf.json`, `capabilities/default.json`, `icons/icon.png` (RGBA placeholder), `src/bin/maccleanup-gui/main.rs`, `gui-web/` (Vite `svelte-ts` template)
- Modify: `Cargo.toml`, `.gitignore` (add `gui-web/dist/`, `gui-web/node_modules/`, `gen/`)

**Interfaces:**
- Produces: binary `maccleanup-gui`. The page calls command `page_loaded(href: String)`; Rust writes `page loaded: <href>` to stderr. With env `SPIKE_EXIT_ON_LOAD=1` the app then exits with code 0.

- [ ] **Step 1:** Create the worktree on branch `spike/gui-packaging` (superpowers:using-git-worktrees).
- [ ] **Step 2:** Scaffold and add dependencies.

```bash
pnpm create vite gui-web --template svelte-ts
pnpm -C gui-web install
pnpm -C gui-web add @tauri-apps/api
cargo add tauri@2 --optional
cargo add tauri-build@2 --build --optional
cargo add signal-hook --optional
```

- [ ] **Step 3:** Hand-edit `Cargo.toml`: the `gui` feature from Global Constraints; `default-run = "maccleanup"`; `[[bin]] name = "maccleanup-gui"`, `path = "src/bin/maccleanup-gui/main.rs"`, `required-features = ["gui"]`. Replace `exclude` with:

```toml
include = [
    "/src", "/tests", "/build.rs", "/tauri.conf.json", "/capabilities",
    "/icons", "/gui-web/dist", "/README.md", "/CHANGELOG.md", "/LICENSE",
]
```

- [ ] **Step 4:** Write `build.rs`:

```rust
fn main() {
    #[cfg(feature = "gui")]
    {
        println!("cargo:rerun-if-changed=gui-web/dist");
        assert!(
            std::path::Path::new("gui-web/dist/index.html").is_file(),
            "gui-web/dist/index.html is missing: build gui-web first \
             (pnpm -C gui-web install && pnpm -C gui-web build)"
        );
        tauri_build::build();
    }
}
```

- [ ] **Step 5:** `tauri.conf.json`: `identifier = "io.github.shayanoh.maccleanup"`, version left to Cargo, `build.frontendDist = "gui-web/dist"`, no `devUrl`, one window labelled `main` (900x600), `app.security.csp = "default-src 'self'; connect-src ipc: http://ipc.localhost; style-src 'self' 'unsafe-inline'"`, bundle inactive. `capabilities/default.json`: window `main`, permissions `["core:default"]`.
- [ ] **Step 6:** Write `main.rs` and make `App.svelte` call `invoke('page_loaded', { href: location.href })` on mount and show the href, with one Svelte transition.
- [ ] **Step 7:** Check the missing-web-files error before building the page.

Run: `cargo build --features gui` (no `gui-web/dist`)
Expected: FAIL containing `build gui-web first`

- [ ] **Step 8:** Build and run.

Run: `pnpm -C gui-web build && SPIKE_EXIT_ON_LOAD=1 cargo run --features gui --bin maccleanup-gui` (Bash timeout 600000)
Expected: stderr `page loaded: tauri://localhost…` (not an `http://localhost:` URL), exit 0. A strict CSP must not blank the page.

- [ ] **Step 9:** Check the TUI build is untouched.

Run: `cargo tree -e normal,build | grep -ciE 'tauri|signal-hook'` → `0`; `cargo test` → pass; `cargo run -- --version` → runs the TUI binary.

- [ ] **Step 10:** Commit on the spike branch.

### Task 2: Package and install like a user

**Files:** none new; fixes to Task 1's files if a check fails (record every fix, it is a spike result).

**Interfaces:**
- Consumes: `maccleanup-gui`, `SPIKE_EXIT_ON_LOAD`.
- Produces: answers to spec questions 1, 2, 3 and 5.

- [ ] **Step 1:** From a clean worktree (`git status --short` empty) with `dist/` built:

Run: `cargo package --features gui`
Expected: PASS with no `--allow-dirty`. If it fails on dirty or build-script-modified files, record the exact message, then try committing `dist/` (the spec's fallback).

- [ ] **Step 2:** Run `cargo package --list`. Expected: `gui-web/dist/index.html` and its assets, `build.rs`, `tauri.conf.json`, `capabilities/default.json`, `icons/icon.png`, `tests/fixtures/…`; no `node_modules`, `docs/` or `.github/`. Record the `.crate` size (crates.io limit: 10 MB).
- [ ] **Step 3:** Unpack `target/package/maccleanup-*.crate` into a new directory under `$S` and install **with no Node on `PATH`**:

```bash
env PATH="$HOME/.cargo/bin:/usr/bin:/bin" cargo install --path "$S/unpacked/maccleanup-0.10.0" --features gui --root "$S/root" --locked
```

Expected: first check `env PATH=… which node pnpm` finds nothing; then both `$S/root/bin/maccleanup` and `maccleanup-gui` exist.

- [ ] **Step 4:** Run: `SPIKE_EXIT_ON_LOAD=1 "$S/root/bin/maccleanup-gui"` → `page loaded: tauri://localhost…`, exit 0.
- [ ] **Step 5:** Repeat Step 3 without `--locked` into a second root (`--force` not needed). Record result.
- [ ] **Step 6:** Install without `--features gui` into a third root. Expected: only `maccleanup`; build log has no `Compiling tauri`.
- [ ] **Step 7:** Record clean build time and binary sizes; commit any fixes on the spike branch.

### Task 3: Every way of quitting

**Files:** Modify: `src/bin/maccleanup-gui/main.rs`

**Interfaces:**
- Produces: with env `SPIKE_BUSY_SECS=20`, the app pretends a job runs for 20 s. Every quit source calls `request_quit(source: &str)`, which logs `quit requested: <source>`; while busy it defers, and exits when the job ends. Log lines also go to the file named by `SPIKE_LOG`, with a final `clean exit` line written after the event loop returns (`run_return`; `App::run` never returns).

- [ ] **Step 1:** Wire: `WindowEvent::CloseRequested` (`prevent_close`), `RunEvent::ExitRequested` (`prevent_exit`), a **custom** menu item `quit` with accelerator `CmdOrCtrl+Q` in place of the predefined Quit, and a thread reading signal-hook's `Signals` for `SIGINT`, `SIGTERM`, `SIGHUP`. Log `RunEvent::Exit` too. An exit we start ourselves after the job must not be prevented.
- [ ] **Step 2:** Test signals without hands: start with `SPIKE_BUSY_SECS=20 SPIKE_LOG=$S/quit-int.log` in the background, send `kill -INT`, then again; same for `TERM` and `HUP`, one log each.

Expected per log: `quit requested: signal …` twice, process alive until the 20 s end, then `clean exit`.

- [ ] **Step 3:** Ask the owner to try, one fresh run each, with the log on: window close button, Cmd+Q, the menu's Quit, Dock → Quit, Ctrl-C in their terminal, closing the terminal tab. Do not test logout. Read each log.

Expected: each has `quit requested`, the app survives until the job ends, and `clean exit` is present. Any route that kills the app at once is a **finding**, not something to hack around beyond Step 1.

- [ ] **Step 4:** Repeat Cmd+Q once with the predefined Quit item, to confirm whether the custom item is needed. Commit.

### Task 4: Record the results

**Files:** Modify (on `main`): `docs/superpowers/specs/2026-12-01-gui-design.md`

- [ ] **Step 1:** Add section `## 12. Spike results`: for each of spec questions 1-5 a yes/no, the evidence, and the exact working `Cargo.toml` feature/include lines, `tauri.conf.json` keys, quit wiring, dependency versions, crate size and build time. List each quit route with its result.
- [ ] **Step 2:** Update sections 7 and 9 where reality differed.
- [ ] **Step 3:** If questions 1-3 failed, or any quit route cannot be deferred, **stop and ask the owner** before phase 1: say what an interrupted move and an interrupted permanent delete would leave behind.
- [ ] **Step 4:** Commit on `main`. Ask the owner before removing the worktree and branch.
