# Temporary files, per-user caches and logs (milestone 7)

Status: proposed 2026-12-07. Decisions already taken with the owner: 24 hours is the
"recent" cutoff; the per-user cache folder (`C`) is in; Logs and DiagnosticReports are in
this batch; the spec comes first, then a plan in `docs/superpowers/plans/`.

## Why

macOS and the programs on it leave files in a handful of folders outside the home folder.
Nothing in MacCleanup can offer them today, because `Policy::classify` treats everything
outside home as protected. Measured on the owner's Mac (2026-12-07, `du -sk`):

| Folder | Size | What is in it |
|---|---|---|
| `/private/tmp` | 2.6 MB | almost nothing (the name suggests more than it holds) |
| `$TMPDIR` (`/var/folders/xx/…/T`) | ~35 MB | `node-compile-cache`, test fixtures, app scratch |
| `/private/var/tmp` | 831 MB | 819 MB `SpeechModelCache`, simulator runtime state, pid files |
| per-user cache `…/C` | ~1.4 GB | thumbnails 371 MB, `clang` 337 MB, Chrome helper 181 MB, Metal 106 MB |
| `~/Library/Logs` | 278 MB | Claude 130 MB, Google 70 MB, CoreSimulator 53 MB |
| `/Library/Logs/DiagnosticReports` | 36 MB | crash reports |

So the gain is in `C` and `/private/var/tmp`, not in `/tmp`. `/tmp` is still included
because it is the folder people expect and other machines fill it.

## Goals

- A **Temporary files** section on the Caches & Projects page (new `SectionKind::Temp`,
  both front ends), one row per top-level entry of each root below, with the usual
  columns (Name, Size, On disk, Frees, Modified).
- A **Logs** section for `~/Library/Logs` and the two `DiagnosticReports` folders,
  same row shape.
- Never offer a file or folder that is in use, being written, or owned by someone else.
- Soft delete and the shared review only; nothing new in how deleting works.

## Non-goals

- No bulk clearing of a whole root, ever: a root itself is never markable, only entries.
- No `/private/var/log`, `/Library/Caches`, `/var/db`, `/System` (root-owned system state).
- No privileged helper and no `osascript`: an entry the current user does not own is not
  listed, so this feature never asks for a password.
- No per-app cleanup commands (for example `qlmanage -r cache`); entries are moved to
  ToBeDeleted like every other folder.

## Roots

Roots are found, never hard-coded per user:

| Root | How found | Entries offered |
|---|---|---|
| `/private/tmp` | fixed (`/tmp` is a symlink to it; resolve with `canonicalize`) | direct children |
| `$TMPDIR` | `confstr(_CS_DARWIN_USER_TEMP_DIR)` (`getconf DARWIN_USER_TEMP_DIR`) | direct children |
| per-user cache | `confstr(_CS_DARWIN_USER_CACHE_DIR)` | direct children |
| `/private/var/tmp` | fixed | direct children |
| `~/Library/Logs` | home | direct children (inside home: the Explorer can already mark; this section adds the open-file and age rules) |
| `/Library/Logs/DiagnosticReports` | fixed | direct children |

The folder two levels up from `$TMPDIR` (`…/0`, `…/X`) holds live per-user daemon state
(`cfprefsd`, Launch Services). It is never listed and never opened by `allow_outside`.

## What is never offered (the filter)

An entry is dropped before it reaches the list if any of these is true:

1. It is not owned by the current user (`st_uid`), or it is a symlink, socket, FIFO or
   device. This hides tmux, ssh-agent and Postgres sockets and root daemons' files.
2. Its name is a pid or lock file: `*.pid`, `*.lock`, `*.sock`.
3. It is `com.apple.CoreSimulator.*` (live simulator state; the Runtimes page owns it).
4. It is our own holding folder, or contains it.
5. It holds a protected item (`Policy::protected_descendant`, as everywhere).

## Protection against files in use

Three layers, cheapest first:

1. **Open files** (`catalog/openfiles.rs`, new). One `lsof -nP -F pn` through
   `CommandRunner` (measured 0.9 s on the owner's Mac), parsed into a set of paths with the
   owning process name. It lists open files, working directories and memory-mapped files,
   so a shell whose cwd is inside `/tmp/foo` or a mapped cache counts. An entry that is
   open, or has anything open under it, becomes `TRow::locked` with the note
   `in use by <process>` (not markable, like a running app). `lsof` only sees processes the
   user may inspect; files held by root daemons are not the user's to move anyway (rule 1).
   If `lsof` fails or times out, **every entry is locked** ("could not check open files"):
   a failed check never means "free to delete".
2. **Recent writes.** An entry whose newest modification inside (`Node::mtime` semantics:
   newest mtime in the tree) is under 24 hours old gets `TRow::kept`: shown, markable by
   hand, skipped by every bulk mark. Apple-owned entries (name starts with `com.apple.`,
   plus `SpeechModelCache`) are also `kept`, with a note that they are rebuilt on demand.
3. **Recheck at delete time.** `lsof` runs again on the delete thread just before the
   batch; an entry that became open is skipped and reported ("skipped: in use"), not
   failed. A file opened between that check and the rename is a known gap (the soft delete
   is a same-volume rename, so the process keeps writing to the moved file; nothing is
   corrupted, but the space is only freed when it closes): `docs/known-limits.md`.

## The per-user cache folder (`C`): what can go wrong

- **It is state as often as cache.** Some entries are databases an app rebuilds slowly or
  not at all (font registry, Spotlight/Launch Services indexes). Mitigation: Apple entries
  are `kept` with a "rebuilt on demand, first start is slower" note; nothing in `C` is ever
  bulk-marked.
- **Live users.** Helpers (`com.google.Chrome.helper`, `com.apple.WebKit.GPU`) hold files
  mapped. Mitigation: the open-file layer includes mmaps; a running helper locks its entry.
- **First-launch cost.** Metal and `clang` caches and thumbnails are rebuilt: slower once,
  then back. The note says so; the review shows the size so the trade is visible.
- **Space may not come back at once.** APFS clones and local snapshots can keep the bytes
  (the existing `Space` model already explains this; rows get Frees from a plain walk).
- **Wrong folder.** `C` must come from `confstr` for the current user; two users on one Mac
  have different folders. Never a path typed in code.

## Integration

- `catalog/tempfiles.rs` (new): `discover_temp(roots, runner)` returns entries with their
  lock/kept state; pure functions for the filter and the age rule, so they test without a
  filesystem where possible. Runs once on the discovery thread (like `discover_apps`),
  results reach the list through a `BuildSource` field.
- `Session` calls `Policy::allow_outside` with exactly the listed entries, as
  `Session::poll_apps` does; `Policy::classify` offers them (and what is inside) as
  Caution. Nothing else outside home changes status.
- Rows outside the scan tree are measured by `walk_row` on `bg::walk_pool()`
  (`frees = disk`). `Screen::Runtimes`-style page selection: `SectionKind::page()` puts
  both new sections on the Caches & Projects page, below the existing ones.
- Pages read once: discovery runs on first show and on `r`; a delete reflects itself
  through `process_refresh`.
- `bridge/lists.rs` and `gui-web/src/types.ts` carry the two sections and the "in use by"
  and "recent" notes; the GUI and the terminal must show the same rows.
- Marking rules: a bulk mark on the section header skips `locked` and `kept` rows; a
  single mark of a `kept` row is allowed with its note in the review; a `locked` row says
  why and does nothing.

## Tests (sandboxes only, never the real folders)

- filter: socket, symlink, pid file, foreign owner and `CoreSimulator` entries are dropped;
- `lsof` output fixture via `FakeRunner`: an open file locks its parent entry; an open cwd
  inside an entry locks it; a failing `lsof` locks everything;
- age rule: an entry 23 h old is `kept`, 25 h old is not;
- a bulk mark skips `kept` and `locked` rows;
- delete-time recheck: an entry that turns open between review and delete is skipped;
- `allow_outside` offers only listed entries, never a root, never `…/0`;
- `tests/render.rs`: both sections render; `tests/session_is_ui_free.rs` still passes.

## Docs and release

Update `CLAUDE.md` (code map, rules), `README.md`, `docs/features.md`,
`docs/safety.md`, `docs/known-limits.md` (the delete-time window; a log folder with one
open file is locked as a whole, so a running app's log folder is not cleanable until the
app quits; the row names the app), and a line under **Unreleased** in `CHANGELOG.md`.

## Decisions (owner, 2026-12-07)

- `SpeechModelCache` (Apple, re-downloaded on demand) is hand-mark only (`kept`), as written.
- A folder with one open file is locked as a whole and the row says which program holds it
  (`in use by Claude`), so the user can quit that program and rescan (`r`). Listing the
  closed files inside a locked folder is not done.

## Built (2026-12-07), deviations

- A busy entry at delete time is reported as a failed move (`in use by X: left where it was`); `DeleteEvent` has no "skipped" kind.
- The real `$TMPDIR` holds over five thousand tiny `com.apple.*` folders, so entries under 1 MiB on disk are hidden and counted in the group line.
- A folder that directly holds a socket or FIFO is never listed (`com.apple.launchd.*` holds the ssh-agent and XQuartz sockets).
- The desktop app shows Caches & Projects one section at a time, so Temporary files and Logs & reports are two more tabs.
- `r` on a list page re-reads the temp folders (through the whole rescan, which waits for a running scan).
