# GUI phase 3c: Home and Time Machine

Status: approved in conversation 2026-12-03 (the owner picked the approach and
said to write this and the plan without further stops unless a question is
theirs). The mockup gate of section 10 still applies.

Builds on `2026-12-01-gui-design.md`, `2026-12-02-gui-phase3a-list-pages-design.md`
and `2026-12-02-gui-phase3b-docker-design.md`. Behaviour of Time Machine:
`2026-11-07-timemachine-design.md` and `docs/features.md` ("Time Machine").
Marking: **(decided)** is the owner's decision; **(my call)** is the author's,
open to correction.

## 1. Intent

Give `maccleanup-gui` its two missing pages. Home is what you land on: how full
the disk is, how the scan is going, where the space is, and one click to get
there. Time Machine shows the local snapshots and deletes them with the same
care as the terminal app. Both apps get the new Home, and both stop wording the
snapshot figure so that it reads as "what deleting snapshots frees".

## 2. Goals, non-goals, anti-goals

Goals: Home in both apps with scan progress, the biggest folders (each opens in
the Explorer, **decided**), a disk bar split into parts, links to Time Machine
and Docker and a To Be Deleted reminder (**decided**: all three, in both); the
desktop Time Machine page with everything the terminal page does; styling like
the pages already built.

Non-goals: working out what is worth cleaning, or any "clean suggested" action
(**decided**); sizes for Leftovers, Uninstall, Caches & Projects or Runtimes on
Home (they would need those lookups at every launch); a graph or details panel
on Time Machine; cancelling a measurement; motion, confetti, keyboard shortcuts
and the parity pass (3d); changing the GUI's sidebar order (3d).

Anti-goals: a disk figure or a snapshot sentence worked out twice; a number that
suggests deleting something frees more than it does; Home triggering Docker,
`tmutil` or any tool; a slower UI thread; anything that jumps while it updates.

## 3. Constraints

- All of `CLAUDE.md` (safety, trust boundary, accounting, responsiveness).
- `session/` and the new shared modules stay free of `ratatui` and UI modules.
- The page sends no path, date or command; only opaque ids from the last
  snapshot. No `{@html}`.
- Real `tmutil` never runs in tests (`FakeRunner`, the fake transport).

## 4. Approaches

Home has one sensible way: the figures and sentences come from the shared core
and each app draws them. Working them out in each front end would write the
same disk arithmetic twice.

| Time Machine page | Trade-off |
|---|---|
| **A. Its own small component**, reusing the global styles, `Tray` and `Reading` | **Chosen (decided).** Some table markup is repeated. |
| B. Stretch `List.svelte` | Less markup, but it is built around folders, sorting, graphs and an inspector; the exceptions would put four working pages at risk. |

## 5. What the snapshot numbers mean

- **Also in snapshots** (`S`): bytes of files that exist now whose blocks a
  local snapshot also holds (`Space::snapshots`). Deleting such a file frees
  nothing until the snapshot is gone, and deleting the snapshot alone does not
  free it either. It is part of the folder's own size.
- **A snapshot's own data** (measured, `snapshots::Held {low, high}`): data of
  files since deleted or rewritten, not held by another snapshot. It is what
  deleting that snapshot alone frees, about.
- Adding measured snapshots up is **not** what deleting them all frees: data
  that two snapshots share is in neither figure, so deleting both can free
  more.

Every sentence in either app follows these three. The "snapshots" figure in the
Explorer's and the lists' details is already of the first kind and stays.

## 6. Home

### Figures (shared, `session/home.rs`)

- Disk: total and free of the scan root's volume.
- **Your folder**: the scan root's footprint, clones and hard links counted
  once. It is worked out on a thread when the scan is idle (`bg::Latest`, one
  job at a time) and again after anything was rescanned or removed from the
  tree. While scanning, the tree's running on-disk total stands in. Clamped to
  the used space. When the root is not the home folder it is labelled with the
  folder's name (my call).
- `S`, shown as "of which also in snapshots": the footprint's figure once known,
  the tree's running one before. Clamped to your folder. The same function feeds
  the Time Machine page.
- **Everything else**: used space minus your folder. While scanning it is
  labelled as not all counted yet.
- To Be Deleted is **not** a slice: the default holding folder is inside the
  home folder, so its bytes are already in "your folder" (and `--holding-dir`
  may put it elsewhere). It appears as the reminder only.
- Total unknown (0): no bar, the other lines stay.
- Biggest folders: the root's five largest sub-folders, with logical and on-disk
  size and a share bar by on-disk size. Once the scan is idle their on-disk
  size is the footprint, as in the Explorer (my call), from the same job.
- Reminders, in this order, each only when its figure is above zero:
  1. `S`: "… of your files are also in snapshots" → Time Machine.
  2. `Docker.raw`'s allocated size (one `stat`, `docker::cli::vm_disk_allocated`,
     read at most once a second while Home is shown; no Docker call): "Docker's
     disk takes … on this Mac" → Docker.
  3. The pending figure (`Accounting::pending`): "To Be Deleted holds …, empty
     it to free the space" → To Be Deleted. The terminal says "ToBeDeleted".
- Scan line: scanning or complete, files, bytes, on disk, as the terminal's
  today.
- Warning when Full Disk Access is off or folders could not be read, with the
  count, as the terminal's today.

### Terminal

```
 Disk      Free 120 GB / 994 GB
 ████████████▓▓▓▒▒▒▒▒▒▒▒▒▒▒▒▒▒░░░░░░
 your folder 410 GB (38 GB of it also in snapshots) · everything else · free
 Used 874 GB   pending 4.2 GB
 ✓ Scan complete · 2.1M files · 430 GB (410 GB on disk)
 Biggest folders
 ▸ Library     ██████████   70 GB   61.4 GB
   Developer   ███████▌     52 GB   48.7 GB
 38 GB of your files are also in snapshots                      →
 Docker's disk takes 64 GB on this Mac                          →
 ToBeDeleted holds 4.2 GB, empty it to free the space           →
```

- Each slice has its own glyph as well as its colour, also in ASCII mode.
- Home gets a cursor over the folders then the reminders. Up/down (and `j`/`k`,
  paging, top/bottom) move it; `Enter`, `l` or right opens; **one click opens**
  (my call: the owner asked that clicking go there). Startup focus stays on the
  menu, so the first `Enter` only moves focus, as today.
- A folder opens in the Explorer, inside that folder (`Out` goes to the root).
- On a short terminal the reminders and the warning are kept and fewer folders
  are listed.

### Desktop

A page in the existing style: a headline of free space, the bar with a legend
(the "also in snapshots" part hatched inside your folder), the scan line (the
spinner; it holds its height), the folder table, the reminder rows, the warning
bar. Folder and reminder rows are buttons: one click opens. A folder opens the
Explorer on it with "← Back to Home". Rescan button: everything.
**The desktop app opens on Home** (my call, as the terminal does); the bridge's
own start page and the tests' sample stay on the Explorer.

## 7. Time Machine

### Shared words (`snapshots/describe.rs`, no `ratatui`)

Date wording, a held range, the kind column, a row's size cell state (not
measured, queued, waiting, measuring with files and bytes, measured), the status
line's words, the empty-list reason, and:

- Headline, nothing measured: "3 snapshots · what deleting them frees is not
  measured yet".
- Headline, some or all measured: "measured 2 of 3: about 3.1 - 3.9 GB added
  up; deleting them can free more (data two share is in neither)". (my call: a
  truthful form of the sketch's "deleting them would free")
- With exactly one snapshot, measured: "1 snapshot · deleting it frees about
  3.1 - 3.9 GB". The headline is empty while the list is unread or the listing
  failed.
- Under it: "38 GB of your files are also in snapshots: deleting those files
  frees nothing until the snapshots are gone". Omitted at zero.
- A snapshot command's figure in a review: "holds about X of its own" (the high
  end) when measured, "size not measured" otherwise. Today the terminal says
  "up to 0 B" for an unmeasured one. (my call: fix both)

Sizes are worded by the caller's `SizeWords`, as in `docker/describe.rs`.

### Terminal

The headline replaces "held by snapshots … (the scan's total) · measured …"; the
"also in snapshots" line is a new row under the free-space line; list and keys
are unchanged. The review shows the figure above.

### Desktop

```
 Time Machine                                    Measure all   Rescan
 <headline>                                   ◌ measuring 1 of 2 · 0:42
 <also in snapshots line>
 free now 120 GB · 118 GB at start
 ▌ ☐ TIME MACHINE · 3 snapshots · 1 marked
     Snapshot                Frees (about)            Kind
   ☐ ● 2026-12-01 09:00:12   730 MB - 1.2 GB          Time Machine
   ☑ ● 2026-12-02 09:00:40   ◌ 120k files, 1.4 GB     Time Machine
   ☐ ● 2026-12-03 09:00:03   queued                   Time Machine
     ● com.apple.os.update…  -                        system, kept
```

- Rows oldest first, then the system's, dimmed with no checkbox. Clicking a row
  or its box toggles the mark (the page has nothing else to select). A row is a
  `role="row"` element holding its own buttons, which stop the click from also
  reaching the row, as on the list pages.
- The band's checkbox marks or unmarks every Time Machine snapshot
  (`Session::set_all_snapshots`, which states the wanted outcome).
- An unmeasured row has a "Measure" button where its size will be; "Measure
  all" at the top. Asking while one runs queues, with the session's notices.
- The running measurement shows on its row, and its position and elapsed time
  on the totals line with `Reading`. Nothing appears or disappears as a row of
  its own. The elapsed time shows at once (no 200 ms delay is needed, but
  `Reading`'s is harmless).
- Reading, no snapshots, and `tmutil` errors read as in the terminal.
- Rescan reads the list again.

### Selection, review, finish

Snapshot estimates are never added to the Mac's "if cleaned" figure.

- **Tray:** snapshot marks get their own words, as Docker's do: "2 snapshots
  marked · measured X - Y added up, 1 not measured". With only snapshots marked
  the big figure is "≥" and the low end of the measured sum (a floor, by section
  5), or "not measured", with "at least, by deleting the marked snapshots"
  beside it, and no "free becomes" sentence. With folders marked too, the Mac's
  figure leads and the snapshot words join the text.
- **Review:** the recap shows the snapshot count and measured figure; a review
  of snapshots only does not say "+0 B free after cleaning". Each command shows
  the shared figure above.
- Confirmation, native question (it lists the commands, 3a's cap) and order
  (oldest first) come from the session unchanged.
- **Finish:** the free-space figure follows the session's free space while
  `Settle` is watching, with "space is being released, updating", as the
  terminal's result screen does. This applies to every finish dialog (my call:
  the terminal always shows the live figure).

## 8. Bridge

- `PageName::home` and `PageName::time_machine`. A snapshot carries `home` or
  `time_machine` only while shown, and neither builds the Explorer listing.
  `back` may be `home`.
- `src/bridge/home.rs`: the view from `session::home`; folder ids are hashes of
  the path, resolved only against what was last sent.
- `src/bridge/timemachine.rs`: rows with hashed ids (the date never leaves
  Rust as something the page sends back), headline, lines, status, band.
- Commands (names are proposals): `open_home_folder {id}`, `show` for the
  reminders, `toggle_mark {page: "time_machine", id}`, `mark_snapshots
  {marked}`, `measure {id | null}` (null: all; the session ignores repeats),
  `rescan` extended to both pages.

## 9. Core changes

- `session/home.rs`: `HomeState` on the session, polled in `Session::poll` while
  Home or Time Machine is shown; `Session::home_summary()` returns plain data;
  `Session::also_in_snapshots()`.
- `session/snapshots.rs`: `set_all_snapshots(marked)`; `mark_all_snapshots`
  uses it.
- Opening a folder from Home goes through each front end's own folder stack
  (as `show_in_explorer` does); the session needs no new navigation.

## 10. Look and the mockup gate

Same styling **(decided)**. Clickable mockups of Home and Time Machine in
`gui-web/mockups/`, built on `app.css`, after the shared and terminal work.
**No desktop page is built until the owner approves them.**

Approved by the owner on 2026-12-03 as shown, which settles: Home's Full Disk
Access warning sits at the top, as on the other pages (not last, as section 6
lists it); the Time Machine headline keeps room for two lines; below 990 px the
tray puts the figure above what it means and keeps every word; the review recap
shows the measured range as the gain.

## 11. Testing

- `session/home.rs`: clones counted once (an APFS `cp -c` sandbox), clamping,
  reminders present only above zero and in order, folder order, recompute after
  a rescan, nothing spawned while a job is pending.
- `snapshots/describe.rs`: both headlines, the figure wording, every cell state.
- Terminal: `tests/render.rs` (Home bar, cursor, short terminal, ASCII; Time
  Machine's new lines; the old "held by snapshots" expectation of the Time
  Machine page changes, the Explorer's and details' ones stay), cursor, Enter
  and click tests, `smoke_pty.py`.
- Bridge: views, ids (unknown, stale, a date as an id is refused), marking,
  band, measure and queue, review and tray words, finish follows free space,
  open folder and back, no listing built on either page.
- Playwright: both pages, clicks, measuring states, nothing moves while
  measuring (wide and 900 px), tray and review wording, dist rebuilt.
- By hand in the real window with real snapshots: the list, measuring one, a
  delete.

## 12. Documentation

`CLAUDE.md` (code map, GUI paragraph, Time Machine rule), `README.md` if it
speaks of the GUI's pages, `docs/features.md`, `keys.md`, `known-limits.md`,
`development.md`, the GUI roadmap, `CHANGELOG.md` (the terminal's changes are
user-visible).

## 13. Left to the builder

Type and field names, component split, exact glyphs and CSS.
