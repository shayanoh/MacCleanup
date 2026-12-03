# GUI Phase 4 (CI, release, docs) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** CI proves what users install, a tag ships both programs, the README says how.

**Architecture:** Checks and packaging live in two shell scripts; `ci.yml` runs them and is reused by `release.yml`.

**Tech Stack:** GitHub Actions, POSIX sh, cargo, Vite.

**Spec:** `docs/superpowers/specs/2026-12-03-gui-phase4-release-design.md`

## Global Constraints

- No release: no tag, no `cargo publish`, no `cargo release`.
- Existing `tar.gz` files unchanged (default features).
- `build` and `publish` jobs need no Node.
- Runners: `macos-15-intel`. MSRV 1.95.
- `cargo install` runs locally only with `--root` in a temporary folder.

## Review Focus

- A tag pushed from a commit whose checks fail: nothing may be built or published.
- A stale or missing committed `gui-web/dist` or `gen/schemas`: CI fails.
- A script run from another directory, with a dirty `target/`, or twice into the same output folder: right files, no stale content in the zip.
- A downloaded zip: after unzipping the binary is executable, and the README's commands work word for word.
- Release job `needs`: `publish` still comes after everything that can fail.

---

### Task 1: the crate check

**Files:** Create `scripts/check-crate.sh`.

- [ ] Write the script (spec, "Decisions").
- [ ] Run `RUSTUP_TOOLCHAIN=1.95 scripts/check-crate.sh --allow-dirty`. Expected: ends `CRATE OK`.
- [ ] Show it can fail: with a file of `gui-web/dist` not in the crate (a bad `include`, temporarily), expected: names the missing file, exit 1.
- [ ] Commit.

### Task 2: packaging

**Files:** Create `scripts/package.sh`.

- [ ] Write the script. Bad arguments exit 2 with usage.
- [ ] Run for `x86_64-apple-darwin` and `aarch64-apple-darwin` with a temporary output folder; run again into the same folder. Expected: 2 archives and 2 `.sha256` per target, `shasum -c` OK, `lipo -archs` matches, unzipped binary is executable; the x86_64 ones print the version.
- [ ] Commit.

### Task 3: licence notices

**Files:** Create `gui-web/public/licenses/{svelte,clsx,tauri-api}.txt` (copies from `node_modules`); rebuild `gui-web/dist`.

- [ ] Copy, `pnpm build`. Expected: `gui-web/dist/licenses/` has five files; `pnpm format:check` passes.
- [ ] Commit.

### Task 4: workflows

**Files:** Modify `.github/workflows/ci.yml`, `.github/workflows/release.yml`.

- [ ] `ci.yml`: `workflow_call`; `--locked`; job `crate` (1.95, `scripts/check-crate.sh`).
- [ ] `release.yml`: job `guard` (tag checks); `verify: uses ./.github/workflows/ci.yml`, needs `guard`; `build` runs `scripts/package.sh` and uploads zips; the rest unchanged.
- [ ] Validate both files with actionlint (in a temporary venv). Expected: no findings.
- [ ] Commit.

### Task 5: documents

**Files:** `README.md`, `CLAUDE.md`, `docs/development.md`, `docs/known-limits.md`, `docs/features.md`, `CHANGELOG.md`, the roadmap.

- [ ] README "Install": GitHub releases, cargo install, from source; each command run first (downloads against Task 2's files).
- [ ] CLAUDE.md (commands, code map, parity rule, release step 6), the other documents.
- [ ] Whole check: fmt, clippy and tests with and without `gui`, smoke, `pnpm` check/format/build/test, `git diff --exit-code gui-web/dist gen/schemas`.
- [ ] Commit.
