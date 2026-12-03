# GUI phase 4: CI, release and docs

Builds on section 9 of `2026-12-01-gui-design.md` and the phase 4 list in the
roadmap. Made without a review stop, at the owner's request; no release is made.

## Intent

Every push proves what a user would install, a tag builds both programs for both
architectures, and the README says how to get them.

## Approaches

1. **One list of checks, in `ci.yml`, called by the release** (chosen).
   `ci.yml` gets `workflow_call`; `release.yml` runs a tag guard and then
   calls it. A release can never check less than a push did, and the checks are
   exercised long before the first tag.
2. Copy the new steps into the release's `verify`: two lists that drift, and the
   release's copy only runs on a tag.
3. Check only at release time: a broken crate would be found after the tag.

## Decisions

- Two scripts, so CI and a developer run the same thing:
  - `scripts/check-crate.sh [cargo args]`: a default build has no `tauri`,
    `wry` or `tao` in its tree; `cargo package --list` has every file of
    `gui-web/dist` and the other files the GUI build needs; the packed crate,
    unpacked without `Cargo.lock` or `target/`, installs with `--features gui`
    and both programs exist and print the version. The toolchain is chosen by
    `RUSTUP_TOOLCHAIN` (CI: the `rust-version`, 1.95).
  - `scripts/package.sh TARGET TAG [OUT]`: the release files of one target:
    the terminal `tar.gz` exactly as before (default features), and the
    desktop `zip` (built separately with `--features gui`), each with a
    `.sha256`.
- CI runs every cargo command with `--locked`, as the release did.
- The zip holds the binary, `LICENSE`, `README.md` and `licenses/` (my
  addition: a licence notice a person can read).
- Licence notices for the web runtime in `dist` (Svelte, clsx,
  `@tauri-apps/api`) are copied beside the font licences.
- The README describes the zip and `cargo install --features gui` as arriving
  with releases after 0.10.0, which has neither.

## Non-goals

No `.app` bundle, signing or notarizing. No release. The Rust crates' licences
are not collected (unchanged from the terminal downloads).

## Left to the builder

Script details, wording, job names.
