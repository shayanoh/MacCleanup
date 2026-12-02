# GUI phase 3a: the four list pages

Status: approved by the owner on 2026-12-02, including every (proposal); built
the same day, with the owner's review notes folded into section 6.

Builds on `2026-12-01-gui-design.md` (the GUI design); everything there still
holds. Marking: **(decided)** is the owner's decision; **(proposal)** is the
author's call, open to correction.

## 1. Intent

Bring Caches & Projects, Runtimes, Uninstall and Leftovers into
`maccleanup-gui`, with the terminal app's behaviour and the approved look: nicer
visuals and mouse-first use. This is the first of four slices of phase 3
(decided):

| Slice | Content |
|---|---|
| **3a (this document)** | consent fix, the four list pages, no "Reload" menu |
| 3b | Docker and its file browser (mockup first) |
| 3c | Time Machine and Home (Home mockup first) |
| 3d | confetti, the rest of the motion, reduced motion, parity pass |

Only Docker and Home get new mockups (decided).

## 2. Goals, non-goals, anti-goals

Goals: the four pages show what the terminal pages show and allow what they
allow; marks stay one shared selection; the native question describes exactly
what will run; the web view's "Reload" menu is gone.

Non-goals: Docker, Time Machine, Home; confetti and new motion; page keyboard
shortcuts and custom context menus (3d); CI and release (phase 4).

Anti-goals: a listing, filter, sort or marking rule written again in
TypeScript; the terminal app behaving differently (except the section figures,
section 6); a slower Explorer; breaking
its folder motion.

## 3. Constraints

- All of `CLAUDE.md` (safety, accounting, responsiveness, trust boundary).
- The page names things only by opaque ids from the last snapshot, never a
  path, command or `LineKey`. No `{@html}`.
- Nothing slow on the UI thread; the `command` handler stays
  `#[tauri::command(async)]`; commands other than `confirm` stay quick. A page
  reload can send one twice, so new commands say the state wanted (folds,
  inspect). (proposal) `toggle_mark` and `mark_related` keep toggling, the limit
  `CLAUDE.md` already accepts.
- Real tool commands never run in tests (`FakeRunner`, fake transport).
- App lookups in tests point at a sandbox (`Session::set_app_roots`).

## 4. Approaches

| Approach | Trade-off |
|---|---|
| **A. Own list view: `Targets::lines` to a bridge module to a list component** | **Chosen (decided).** Filter, folds and sort stay in Rust; a second table component. |
| B. Stretch the Explorer's rows and table to draw lists too | One table, but sections, groups and commands become exceptions in folder code; risks navigation and the treemap morph. |

Filtering and folding in the page was ruled out: it repeats rules.

## 5. The consent fix (decided; do this first)

The hole (found by reading the code): the native "Run these commands?" question
lists folder paths only. While it is open, the page can still send
`toggle_force` (which keeps the dialog id) and `commands_shown`, and the yes
then confirms the forced commands.

- The question lists the command lines, for the review and for the
  irreversible dialog (which can carry commands and today lists only folders).
- Each command also says which install runs it ("via <program>", as the
  terminal review does): `CommandSpec::display` shows only the file name, so two
  installs of pnpm or npm look the same. The GUI review shows it too.
- A review of folder moves that needs the password (and no commands) gets its
  own words; today it asks "Run these commands?" with "0 command(s)".
- Forced commands come first and are marked as forced at the **start** of their
  line, so cutting a long line cannot hide it. Text is cleaned like every other
  text from the session.
- (proposal) At most 20 command lines, counting every command that will run
  (also those grouped under one review row), then "and N more (M of them
  forced)".
  The commands cut off are approved by count only (accepted with the fix).
- `confirm_after_native` refuses if what would run changed while the question
  was open. (builder's choice) Either compare a fingerprint of every command
  that will run (each `effective_spec()`, grouped ones included) and every item
  path, never figures that fill in by themselves (`joint_frees`, `space`,
  `space_ready`); or let `toggle_force` give the dialog a new `DialogId`, so the
  stale-id check refuses (enough only while it is the one thing that changes a
  review).
- Tests: force toggled **and `commands_shown` sent again** while the question
  is open is refused (without the second step today's code already refuses); an
  unchanged question confirms; the prompt contains the lines and programs.

## 6. The list pages

### Bridge (`src/bridge/lists.rs`)

- `PageName` gains `caches`, `runtimes`, `uninstall`, `leftovers`, mapped to
  `Screen::Targets`, `Runtimes`, `Uninstall`, `Leftovers`. `show` calls
  `Session::show`, which starts discovery.
- The snapshot carries a list view only while a list page is shown, and no
  other page's rows are built or sent then.
- The view is the lines of `Targets::lines(filter, page)`: section bands,
  group headers and item rows, in order, with everything the terminal app
  draws on them (section list below).
- A line id names the same line across rebuilds of the list (the list is
  rebuilt twice a second while scanning, and a click must not be refused just
  because the order moved). It resolves only against lines last sent.
- Commands (proposal for names): `toggle_mark {page, id}` (a row, a group or a
  section, through `Session::toggle_target`, with the page the **bridge**
  shows), `set_fold {id, open}`, `fold_all {open}`, `inspect {id | none}` (the
  bridge keeps the inspected line, asks `request_holders`, and sends its
  details), `mark_related {id}`, `show_in_explorer {id}`, `rescan`.
  A command for a page other than the one shown is refused.
- The bridge sets `Session::list_sort` from its sort. Sort is shared with the
  Explorer, as in the terminal app. (proposal) Reversing, which only the GUI
  has, reorders rows within groups and groups within sections; sections keep
  their fixed order.
- The filter belongs to one page. A list page keeps its filter and inspected
  line for when it is shown again (decided by the owner on review: coming back
  finds the page as it was; the web page keeps the scroll per page and tab).
  Match positions for highlighting come from Rust.
- Caches & Projects is shown in two tabs, **Projects** and **Tools & caches**:
  each has its own lines, graph and totals (`set_tab`). The terminal app keeps
  one list and narrows its graph to the section under the cursor, as its
  Docker page does.
- After `show_in_explorer` the Explorer offers "Back to <page>" until another
  page is shown.
- Refusals by the session arrive as notices, shown as today's toast.
- (proposal) Up to 5000 lines per snapshot, then "N more not shown".
  Uninstall with many apps can pass the Explorer's 500. Measure on a real
  machine; window the list if the page stutters.

### What each page shows

- Section bands: title, size on disk, marked count and what the section's marks
  free (see below); on Uninstall and Leftovers the "home folder
  still scanning" remark.
- Group headers: fold, title, subtitle, marked `n/m`, totals in the number
  columns, "Apple's own" and "running" tags (such lines dimmed), mark state.
- Item rows: checkbox with marked / covered / unmarked, folder, file or command
  icon, safety, name with filter highlight, "(kept)", "(running)",
  "(Apple's)", share bar within the group, queued and still-scanning states, a
  command row's Frees as "≤".
- Columns, sortable by header: Name, Size, On disk, Frees, Modified; on
  Uninstall the last column is Opened (`never` for none).
- Graph above the list: treemap or bars of the groups shown, named by their
  short label, safety and marked as the terminal app works them out, hover
  linked to the group header, click selects it. No nesting, no motion.
- Inspector: for a row, safety, path, how it comes back, command line and
  program, note, the space figures (or "outside the scan", or "still
  scanning"), what everything marked frees, and the folders that also hold this
  data with their mark state, with a "mark related" button on Caches &
  Projects only. A "Show in Explorer" button. For a header, what marking it
  does.
- Status: scan activity, tool lookup, apps lookup and list build with their
  bars; the Full Disk Access warning; "scan root is not your home folder".
  An empty list shows the terminal app's reason (busy, filter matches nothing,
  Spotlight off, nothing found, still scanning).
- Totals line, "N shown of M" while filtering, fold all / unfold all.
- Selection tray: also "+ up to X by tool commands".
- Sidebar: the four entries stop being dimmed.

Review, irreversible, working, finish, manual-command and notice dialogs
already exist; check each with command reviews, force, retry and the
administrator batch. The finish dialog must also read right after a run of
commands only (today it would say "Moved 0 B ... in To Be Deleted").

**Section figures (decided).** The session works out "what the marks free" only
for Projects and for everything else together (`Session::section_frees`), so in
the terminal app every Runtimes, Uninstall or Leftovers band with marks shows
the same lumped figure, and marks outside the scan (apps in `/Applications`)
count in neither. Fix it in the session, one figure per section; both front ends
show it.

### Gaps in the GUI today that these pages need

- (proposal) **Rescan**: the GUI has none. Add a button: everything on the list
  pages, this folder or everything in the Explorer, refused while scanning with
  the terminal app's notice.
- (proposal) **Full Disk Access warning**: the GUI has none. Show it on the
  Explorer and the list pages.

### Look (decided)

The approved Caches & Projects mockup shows group cards with a line of
explanation under each item and the command it runs. Keep that. It lacks things
the terminal page has: the graph, sortable Size / On disk / Frees / Modified
columns and the inspector. Add them, styled like the Explorer. The mockup's
"Mark all safe" button is left out: no such button (decided). The plan stops
after the Caches & Projects page so the owner can look at it before the other
three are built.

## 7. No "Reload" menu (decided)

The page cancels the web view's context menu everywhere except in text fields,
which keep Copy and Paste. Playwright checks the event is cancelled; by hand in
the real window, check that "Reload" appears nowhere, text fields included. If a
text field's menu still offers it, cancel the menu there too (Copy and Paste
stay in the Edit menu and on the keyboard).

## 8. Testing

- Bridge tests: each page's lines match `Targets::lines`; ids (unknown, old
  page, surviving a rebuild); marking a row, group, section; folds; filter;
  sort and reverse; refusals become notices; the consent cases of section 5.
- Playwright against the fake transport: each page, marking, folding, filter,
  inspector, graph click, command review with force, the context menu.
- `cargo test`, clippy with and without `--features gui`, `smoke_pty.py`,
  `pnpm format`, rebuilt committed `gui-web/dist`.
- By hand in the real window: each page once, and the native question.

## 9. Risk kept as it is

A review of folder moves that needs no administrator is confirmed without the
native question, as `Enter` does in the terminal app. With these pages a compromised web page could
so move apps and folders the user can write to ToBeDeleted (recoverable; items
needing an administrator get the native question and the macOS password
prompt).

## 10. Documentation

Update `CLAUDE.md` (GUI paragraph and code map), the GUI roadmap (3a to 3d),
`docs/features.md` / `known-limits.md` / `development.md` where they speak of
the GUI, and `CHANGELOG.md`.

## 11. Left to the builder

View types and field names, the split of Svelte components, how column helpers
are shared with the Explorer, how line ids are derived.
