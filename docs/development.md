# Development

For contributors. Project rules and the code map are in [`CLAUDE.md`](../CLAUDE.md).

## Checks

```bash
cargo fmt                                   # format
cargo clippy --all-targets -- -D warnings   # lint
cargo test                                  # unit and integration tests
cargo build && python3 -I scripts/smoke_pty.py target/debug/maccleanup   # end-to-end run in a pseudo-terminal
RUSTUP_TOOLCHAIN=1.95 scripts/check-crate.sh --allow-dirty                # the packed crate installs, with and without the GUI (minutes)
```

The smoke script drives the real binary in a throwaway `HOME` (explorer, filter, mark, review, soft delete, restore, rescan, the Caches & Projects screen, the irreversible path, quit); set `DUMP=1` to print the screens it sees. A few slow checks only run on request, for example `cargo test --release stress_ -- --ignored --nocapture` (timing on a clone-heavy tree) and `cargo test real_uv -- --ignored --nocapture` (cancelling the real `uv` while it waits on a held cache lock, in a throwaway cache).

## The desktop app (`maccleanup-gui`)

Built with `--features gui`; a default build compiles no Tauri crate and needs
no Node.

```bash
(cd gui-web && pnpm install && pnpm build)              # the page; gui-web/dist is committed
(cd gui-web && pnpm check && pnpm format:check && pnpm test) # types, format, Playwright
cargo run --release --features gui --bin maccleanup-gui # the real window
cargo clippy --all-targets --features gui -- -D warnings && cargo test --features gui
node scripts/make-icons.mjs                             # icons/ from icons/icon.svg
```

`pnpm test` runs against the built `gui-web/dist`: run `pnpm build` first, or it tests the old page.

Run pnpm from inside `gui-web` (as above): from the repository root Corepack picks another pnpm version than the one `gui-web/package.json` pins and refuses.

Format the web files with `pnpm format` (inside `gui-web`); CI runs `pnpm format:check`, which covers the `.svelte` files too.

Playwright runs in Chromium; the window is WebKit, so after changing motion or layout also run `pnpm exec playwright install webkit && pnpm exec playwright test --browser webkit`.

Under heavy machine load the timing test `catalog::command::tests::the_last_line_of_output_is_available_while_the_command_runs` can fail with the default thread count; run `cargo test -- --test-threads=4` then. In WebKit, Playwright's own waits before a click or double click take about 135 ms, longer than some of the page's delays: a test of a pending timer must use `dispatchEvent`.

Only a real window shows threading, the macOS alert, the Dock icon and the security policy as the app applies it; the tests use a fake asker and a browser. Check those by hand after changing `src/bin/maccleanup-gui/` or the policy, always with a throwaway `HOME`.

The page calls the held folder “To Be Deleted”; the terminal app and `~/ToBeDeleted` keep the one-word name.

A single click on a folder row or box waits 500 ms (the macOS default double-click time) for a second click before it shows the details, so a double click does not flash them. The motion between folders (`gui-web/src/navigate.ts`, 600 ms) animates lifeless copies: the list slides, and in the treemap boxes with the same name in both folders move, resize and crossfade while the others fade and zoom. It reads box positions from their inline styles (the targets, not a place half way there) and waits two frames so the map knows its new width. It is off with `--no-animation` or reduced motion. While a scan runs, boxes also glide to their new sizes.

The window always loads the committed `gui-web/dist`, so rebuild it after
changing the page (CI fails when it differs from a rebuild).

A snapshot arrives up to ten times a second, so drawing it must stay cheap: the page keeps it in `$state.raw`, `gui-web/src/share.ts` reuses every unchanged part (list items by `id`), and nothing per row may build a formatter or similar. An id names a thing, never its position. A list page is destroyed when another page is shown: what must survive (selection and scroll per page and tab) lives in `List.svelte`'s (or `Docker.svelte`'s) module script, filter and inspected line in the bridge (`Bridge::places`). What comes and goes while reading must not move the page: on the Docker page and its file browser `Reading.svelte` appears after 200 ms on the totals line, which has a height of its own (beside the totals in the browser, in their place on the Docker page). `Grip.svelte` is the resize handle of the details column (width in `--details`, 300 to 560 px).

Home and Time Machine are small components of their own (`Home.svelte`, `TimeMachine.svelte`) on the shared styles, `Tray` and `Reading`; their clickable mockups are `gui-web/mockups/home.html`. A figure about snapshots is never added to the Mac's: the tray, the sidebar gauge and the review keep it apart.

Rules the front end must keep:

- The page is not trusted. It names things only by ids from the last snapshot.
- Anything that needs an explicit yes (a review with commands, delete for good,
  the quit warning) is asked in a native dialog from Rust
  (`Outcome::AskNative`, `Bridge::confirm_after_native`); the page cannot give
  that consent, and has no dialog permission.
- Quit goes through `Session::request_quit`. The menu's Quit is our own item.
  Dock Quit cannot be cancelled, so `RunEvent::Exit` blocks until no job runs
  (`quit::finish`); nothing there may use `println!`.

## Design documents

- Design: [`superpowers/specs/2026-11-06-maccleanup-design.md`](superpowers/specs/2026-11-06-maccleanup-design.md)
- Every page has its own design in [`superpowers/specs/`](superpowers/specs/) and its plan in [`superpowers/plans/`](superpowers/plans/) (Caches & Projects, Docker, Time Machine, Runtimes, Uninstall and Leftovers). Caches & Projects section 11 records what was built and what is deferred.

## Releasing

A release is an annotated version tag. Pushing `vX.Y.Z` runs `.github/workflows/release.yml`:

1. **guard** and **verify**: the tag must equal the `Cargo.toml` version, point at a commit on `main` and have a `CHANGELOG.md` entry; then the whole CI workflow (`ci.yml`) runs on it: format, clippy and tests with and without `--features gui`, the smoke script, the web page's build, checks and tests, and the crate check.
2. **build**: `scripts/package.sh` for `aarch64-apple-darwin` and `x86_64-apple-darwin` (the Apple Silicon one is cross-compiled on the Intel runner, so it is built but never run in CI): the terminal app as a `.tar.gz` and the desktop app as a `.zip`, each with a `.sha256` file. No Node: the web page is committed.
3. **publish**: `cargo publish` to crates.io. This job uses the `release` environment, so it can wait for your approval. A crates.io version can be yanked but never reused, which is why it comes after everything that can fail.
4. **release**: a GitHub release whose notes are the version's `CHANGELOG.md` section, with the binaries attached.

Each job needs the one before it, so a failure stops everything after it.

CI and the release jobs run on `macos-15-intel` for now: Apple Silicon runners were often too crowded to start a job. GitHub ends Intel macOS runners in late 2027, so this has to move back before then.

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
