# Development

For contributors. Project rules and the code map are in [`CLAUDE.md`](../CLAUDE.md).

## Checks

`rust-toolchain.toml` pins the Rust that development, CI and releases use (rustup installs it on first use; `rustup toolchain install` does it by hand). To move to a newer Rust, change the version there and fix what its clippy reports. The oldest supported Rust is separate: `rust-version` in `Cargo.toml`, checked by CI's `crate` job.

```bash
cargo fmt                                   # format
cargo clippy --all-targets -- -D warnings   # lint
cargo test                                  # unit and integration tests
cargo build && python3 -I scripts/smoke_pty.py target/debug/maccleanup   # end-to-end run in a pseudo-terminal
RUSTUP_TOOLCHAIN=1.100 scripts/check-crate.sh --allow-dirty                # the packed crate installs, with and without the GUI (minutes)
```

The smoke script drives the real binary in a throwaway `HOME` (explorer, filter, mark, review, soft delete, restore, rescan, the Caches & Projects screen, the irreversible path, quit); set `DUMP=1` to print the screens it sees. A few slow checks only run on request, for example `cargo test --release stress_ -- --ignored --nocapture` (timing on a clone-heavy tree) and `cargo test real_uv -- --ignored --nocapture` (cancelling the real `uv` while it waits on a held cache lock, in a throwaway cache).

## The window (`--features gui`)

One program: `maccleanup` draws the terminal app, and when it was built with
`--features gui`, `maccleanup --gui` draws a native AppKit window from the same
code ([Native Shell](https://nsh.dev) 0.10, plain `cargo`; never the `nsh`
command). A default build compiles no window crate and needs no Node.

```bash
cargo run --release                          # the terminal app
cargo run --release --features gui -- --gui  # the window
cargo clippy --all-targets --features gui -- -D warnings && cargo test --features gui
MACCLEANUP_LOG_FILE=/tmp/m.log RUST_LOG=maccleanup=debug cargo run   # the terminal is drawn over stderr: log to a file
```

`src/front/` is the whole front end: `mod.rs` opens the session; `app.rs` the
root, sidebar and the 50 ms loop; one file per page (`home`, `explorer`,
`list` for the four cleanup lists, `docker`, `browse`, `timemachine`, `held`);
`dialogs`, `footer`, `keys`, `icons`, `theme`, `treemap`; `tui*.rs` is our own
small terminal host and `gui.rs` the window. A snapshot is built on its own
thread (`session.rs`) because a long list takes longer than one tick. The
terminal draws on an 8x16-point grid: sizes go through `ui::gx` and `ui::gy`
(points in a window, cells in a terminal). `--ascii` swaps the Nerd Font icons
for plain letters. Only a real window shows threading, the second yes/no question, the
Dock icon and the quit handling; check those by hand, always with a throwaway
`HOME`. The earlier terminal app (ratatui) and desktop app (Tauri + Svelte) were
removed when the nsh front end replaced them; the last commit on `main` that has
them is `b42ce93` (their code and the web page's `dist` are there).

The app calls the held folder “To Be Deleted”; `~/ToBeDeleted` keeps the one-word name.

Rules the front end must keep:

- It names things only by ids from the last snapshot, never a path or command
  text, and never decides what may be marked, confirmed or deleted.
- Anything that needs an explicit yes (a review with commands, delete for good,
  the quit warning) goes through `Outcome::AskNative` and
  `Bridge::confirm_after_native`: a second question, worded by the session,
  answered only by the `y` key or **Yes**.
- Quit goes through `Session::request_quit` (close button, `Cmd+Q`, the Dock's
  Quit, `Ctrl+C`, signals).

## Manual test: the password step (milestone 8)

The automated tests use fakes for the real `osascript` prompt, a cancelled prompt and a session with no GUI. Removing a launch daemon and `port uninstall` were checked by hand for 1.0.0. Before a release that changes `elevate.rs`, run this list on a Mac with a **throwaway app and a throwaway launch daemon** you install for it (an empty `.app` in `/Applications` and a plist in `/Library/LaunchDaemons` that runs `/bin/sleep 3600`, owned by root). Write the result next to each line.

1. **Accept.** Mark the throwaway app, review, confirm with `y`, type the password. The app is gone from `/Applications` and is in ToBeDeleted. Expected: one prompt for everything.
2. **Cancel.** Same, close the prompt. Expected: nothing moved, the "run it yourself" dialog shows the exact `sudo mv` and `chown` lines, `Esc` gives the slots back (`ToBeDeleted/items` has no empty folders).
3. **No GUI session.** Run from `ssh` into the Mac. Expected: the prompt fails, the manual dialog appears, nothing moved.
4. **Identity guard.** Mark the app, open the review, then in another terminal replace `/Applications/<app>` by a symlink to another folder (`mv` the app away, `ln -s`). Confirm and type the password. Expected: the symlink is left where it is, the result says "changed since the review, look again", the real app was not touched.
5. **Daemon bootout, then move.** Load the daemon (`sudo launchctl bootstrap system /Library/LaunchDaemons/<plist>`), mark it, confirm. Expected: `launchctl print system/<label>` says it is not loaded, the plist is in ToBeDeleted, `pgrep -f "sleep 3600"` finds nothing.
6. **Daemon still running.** Make the daemon ignore a stop (a plist with `KeepAlive` and a program that traps `TERM` is enough), mark it, confirm. Expected: the file stays and the result says "still running after launchctl bootout".
7. **Restore of a daemon.** Restore the item from ToBeDeleted (`r`). Expected: a question that says it asks for the password, `y`, the prompt, then `ls -l /Library/LaunchDaemons/<plist>` shows `root wheel` and `launchctl bootstrap` loads it again. Also check the same on an old build: the restore fails with a permission error (this confirms the gap the feature closes).
8. **Cancelled restore.** Restore again and close the prompt. Expected: the manual dialog with `sudo mv` and `chown <uid>:<gid>`; run them by hand, press `r`, the entry leaves ToBeDeleted.
9. **`port uninstall`.** With MacPorts installed, install a small port with an app bundle, mark its app in Uninstall, confirm. Expected: one prompt, the review row said "asks for your password; cannot be cancelled once started", the app folder is gone and `port installed` no longer lists it.
10. **Receipt moved out and back** (added with the receipts, milestone 8 Task 19): install a throwaway `.pkg`, move its receipt out through the prompt, `pkgutil --pkgs` must not list it; restore it, `pkgutil --pkgs` must list it again.

## Design documents

- Design: [`superpowers/specs/2026-11-06-maccleanup-design.md`](superpowers/specs/2026-11-06-maccleanup-design.md)
- Every page has its own design in [`superpowers/specs/`](superpowers/specs/) and its plan in [`superpowers/plans/`](superpowers/plans/) (Caches & Projects, Docker, Time Machine, Runtimes, Uninstall and Leftovers). Caches & Projects section 11 records what was built and what is deferred.

## Releasing

A release is an annotated version tag. Pushing `vX.Y.Z` runs `.github/workflows/release.yml`:

1. **guard** and **verify**: the tag must equal the `Cargo.toml` version, point at a commit on `main` and have a `CHANGELOG.md` entry; then the whole CI workflow (`ci.yml`) runs on it: the catalog script's tests, format, clippy and tests with and without `--features gui`, the smoke script, a `gui` build, and the crate check.
2. **build**: `scripts/package.sh` for `aarch64-apple-darwin` and `x86_64-apple-darwin` (the Apple Silicon one is cross-compiled on the Intel runner, so it is built but never run in CI): the terminal app as a `.tar.gz` and the desktop app as a `.zip`, each with a `.sha256` file.
3. **publish**: `cargo publish` to crates.io. This job uses the `release` environment, so it can wait for your approval. A crates.io version can be yanked but never reused, which is why it comes after everything that can fail.
4. **release**: a GitHub release whose notes are the version's `CHANGELOG.md` section, with the binaries attached.

Each job needs the one before it, so a failure stops everything after it.

CI and the release jobs run on `macos-15-intel` for now: Apple Silicon runners were often too crowded to start a job. GitHub ends Intel macOS runners in late 2027, so this has to move back before then.

### The rule catalog

`data/catalog/` is a committed snapshot of Homebrew's cask data and Kudu's darwin rules; the app never fetches it. Before every release:

```bash
python3 -I scripts/sync-catalog.py --check   # exit 0 up to date, 1 upstream changed
python3 -I scripts/sync-catalog.py --write   # refetch; read the summary, then commit data/catalog/
python3 -I scripts/test_sync_catalog.py      # the script's own tests
```

The summary is the review: look at new home dot-folder paths and at the count of refused paths. `cargo test catalog::rules` checks the written file against the app's own path rules.

### The changelog

`CHANGELOG.md` follows Keep a Changelog. Add a line under **Unreleased** with every user-visible change (Added, Changed, Fixed, Removed). `cargo release` moves it under the new version heading with today's date. `scripts/release-notes.sh X.Y.Z` prints one version's section; the tag message and the GitHub release both come from it, so it must not be empty.

### Steps for a new version

[`cargo-release`](https://github.com/crate-ci/cargo-release) (`cargo install cargo-release`) does the version bump; `release.toml` turns off its publishing, pushing and tagging, so it only edits and commits.

```bash
# 1. preview, then bump: Cargo.toml, Cargo.lock, CHANGELOG.md and one commit
cargo release minor              # dry run (use patch, minor or major)
cargo release minor --execute
# 2. push the commit and wait for CI on main to go green
git push <remote> main
# 3. tag exactly that version; the message is the changelog
git tag -a vX.Y.Z --cleanup=whitespace -m "MacCleanup X.Y.Z" -m "$(scripts/release-notes.sh X.Y.Z)"
git push <remote> vX.Y.Z
# 4. approve the "publish" job on the Actions page (if the environment requires it)
```

`--cleanup=whitespace` keeps the `### Added` headings (git would drop lines starting with `#`). `git show vX.Y.Z` shows the tag message. Check the preview before `--execute`: it lists the version change and the changelog replacement.

### One-time setup

- Repository secret `CARGO_REGISTRY_TOKEN`: a crates.io API token (scope `publish-update` for this crate is enough once it exists).
- Optional approval gate: Settings > Environments > New environment `release` > Required reviewers. Without reviewers the job runs straight away.

### When something fails

- **Before `publish`** (guard, tests or build): nothing is public. Fix it, then delete the tag and tag the fixed commit again:

  ```bash
  git tag -d vX.Y.Z
  git push <remote> --delete vX.Y.Z
  ```

- **After `publish`**: the version is used for good. For a bad release, bump to the next patch version and run the steps again; `cargo yank --version X.Y.Z` hides the bad one from new installs.
- **`release` failed after `publish`**: re-run only that job from the Actions page.
- A tag with a hyphen (`v0.11.0-rc.1`) is published as a pre-release; give it its own changelog section.

## Installer receipts (`catalog/receipts.rs`)

Receipts are read with `pkgutil --pkgs-plist`, `--pkg-info-plist <id>` and `--files <id>` through the `CommandRunner` (never `--file-info`, never `--forget`). `tests/fixtures/pkgutil/` holds small hand-made outputs in the real shapes: note that `install-location` is relative to the volume (`Applications`, or empty for `/`). To compare with this Mac: `pkgutil --pkg-info-plist <id>` and `pkgutil --files <id>` (read-only).

## App groups from the signature (`catalog/entitlements.rs`)

The Uninstall page reads `com.apple.security.application-groups` from each app's code signature **in process** with the `security-framework` crate (`SecStaticCode::from_path`) and one hand-written declaration of `SecCodeCopySigningInformation` (the crate has no call for signing information) with the `kSecCSSigningInformation` flag. No subprocess, no password; `codesign` was the fallback and is not needed.

Spike, 2026-12-21, on this Mac: a sandboxed Mac App Store app, a hardened one, an ad-hoc signed one, an unsigned bundle, a damaged one (empty `Info.plist`) and a missing path. Each gave a list, no entitlements, or an error code: no crash, no hang. The first read of a large app (Android Studio, Bing Wallpaper) took about 0.8 to 1.1 s while the system warmed its cache; later reads took 10 to 20 ms. The call cannot be interrupted, so it runs on the discovery thread only.

Manual check on a real Mac: `cargo test --lib entitlements -- --ignored` reads Apple's Notes and expects `group.com.apple.notes`.
