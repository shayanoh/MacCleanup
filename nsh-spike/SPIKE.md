# nsh spike (throwaway)

An experiment: MacCleanup's Home and Explorer drawn by [nsh](https://nsh.dev)
(Native Shell) 0.9.0 from the same `maccleanup::bridge::Snapshot` the Tauri
page reads. One Rust `App`, several backends. It never marks or deletes.

## Run

```bash
cd nsh-spike
# AppKit window (plain cargo, no nsh CLI needed)
MACCLEANUP_ROOT=~/programming cargo run --release
# terminal and GPUI, through the nsh CLI (`cargo install nsh-cli --locked`)
MACCLEANUP_ROOT=~/programming nsh run --target tui
MACCLEANUP_ROOT=~/programming nsh run --target gpui
```

`MACCLEANUP_ROOT` is the folder scanned (default: the home folder). The
session is opened lazily in `src/session.rs` because nsh's own runners never
call `main`.

## What was checked

- AppKit: Home renders with real data (seen). Explorer, treemap and the
  folder motion were written and compile, and `treemap.rs` has unit tests,
  but were not reviewed on screen when this was committed.
- Terminal: `nsh package --target tui` builds and the binary draws the sidebar
  and Home in a pty. Explorer, mouse and whether `animate_layout` shows on a
  character grid are untested.
- GPUI: never run.
- Not measured: size, CPU, memory (only an empty app, 25.3 MB, and the first
  Home-only app, 27.5 MB, 74 MB resident idle, were noted).

## Known gaps

- No marks, review or delete; no Bars/Off graph modes; Home reminders are text.
- Opening a folder is "click the selected one" (no double click in a terminal).
- The terminal binary here is nsh's development host with the crate linked
  in, not a `cargo install`-able bin. That needs its own `main` that embeds
  `nsh-platform-tui`'s `AppView` (docs: feature `run-app`); not built.
- nsh crates are 0.9 and declare Rust 1.97; this repo pins 1.95.
