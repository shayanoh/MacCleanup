# GUI phase 3b: Docker and its file browser

Status: approved 2026-12-02, mockups included (`gui-web/mockups/docker.html`);
the proposals the mockups show are decided.

Builds on `2026-12-01-gui-design.md` and `2026-12-02-gui-phase3a-list-pages-design.md`;
everything there still holds. Behaviour of the page itself:
`2026-11-06-docker-design.md` and `docs/features.md` ("Docker"). Marking:
**(decided)** is the owner's decision; **(proposal)** is the author's call, open
to correction.

## 1. Intent

Bring the terminal app's Docker page, and "Look inside" for images and volumes,
into `maccleanup-gui`, with its behaviour and the approved look.

## 2. Goals, non-goals, anti-goals

Goals: everything the terminal page shows and allows (the tree of what holds
what, layers, columns, sort, filter, folds, details, marking, "mark the
containers this needs", the VM-disk trim, read-only browsing, review and finish);
**the same styling as the pages already built (decided)**.

Non-goals: Time Machine, Home (3c); confetti, new motion, page keyboard
shortcuts, custom context menus (3d); browsing containers; changing anything
inside Docker other than what the terminal page can.

Anti-goals: a Docker marking, figure, safety or filter rule written twice (in the
bridge or TypeScript); a different look; the terminal app behaving or drawing
differently; a slower Explorer or list page, or broken folder motion.

## 3. Constraints

- All of `CLAUDE.md` (safety, Docker, accounting, responsiveness, trust
  boundary).
- The page sends no path, command or Docker id; only opaque ids from the last
  snapshot. No `{@html}`. File names, tags and build commands come from images
  and are untrusted: cleaned like all session text.
- Nothing slow on the UI thread. A command may arrive twice after a reload, so
  new commands state the wanted outcome. `toggle_mark` keeps the accepted limit.
- Real Docker never runs in tests (`FakeRunner`, `tests/fixtures/docker/`, the
  fake transport).

## 4. Approaches

| Approach | Trade-off |
|---|---|
| **1. Own Docker component and own small browser view**, reusing the global CSS, `Marked`, `Tray`, `GroupMap`, `Treemap` and the folder motion | **Chosen (decided).** The Explorer and list pages stay untouched; some table markup is repeated. |
| 2. Stretch `List.svelte` / `ListView` and give the Explorer a read-only mode | Less repeated markup, but exceptions in two large components and a risk to the Explorer's motion. |

For "Look inside" the owner chose its own full view over a panel beside the list
(**decided**). Recomputing Docker's figures in the bridge was ruled out.

## 5. First: shared Docker logic leaves the drawing code

`src/ui/docker.rs` works out things both front ends need. Move them to
`src/docker/` (no `ratatui`, no glyphs); the terminal app draws the same as
before (`tests/render.rs`, `smoke_pty.py`):

- the items of a section, its size and count, what its marks free;
- the total a line's share bar is relative to;
- safety of an item; item tags (dangling, unused, running, stopped, paused, in
  use, shared, biggest) and what a row's Frees says (`-`, "shared", "≤");
- last used, with the "worked out" flag; layers shared with other images;
- the graph's contents (top-level items of a section, with safety and marked);
- the details of a line, as plain data (heading, text, dim, warning, good);
- the empty-list reason, the totals and the VM-disk figures.

## 6. The Docker page

### Layout (decided: one tab per section; the VM disk is a strip)

```
 Docker                          Rescan  Fold all  Unfold all  ⌕ Filter  graph
 status: reading Docker… / warning / why it cannot be read
 ┌ VM disk strip ─ ☐ Shrink VM disk · 64 GB on disk, 21 GB in use · ≤ 43 GB ┐
 [ Images 14 · 18 GB ] [ Volumes 6 · 2 GB ] [ Build cache 120 · 4 GB ]
 treemap / bars of the tab's top-level items                     │ inspector
 Name                 Size   Frees   Last used   Created         │
 ▌ IMAGES  band: count, size, marked, what the marks free        │
 ▸ ☐ ● postgres:16 ›  412 MB 388 MB  ~3 d ago    2 mo ago        │
 selection tray
```

- Tabs: **Images** (with the containers they hold, their volumes, their layers,
  and containers whose image is gone), **Volumes** (those nobody uses, as in the
  terminal), **Build cache**. Same tab styling as Caches & Projects.
- The strip replaces the VM DISK section and is always visible, whatever tab or
  filter: `Docker.raw` on disk, in use inside, not given back, the trim's
  checkbox and "≤" figure. It is built from the analysis and the marks, not from
  the filtered lines (the filter can hide the trim line). (proposal) It says
  when the trim came along with marked removals. Clicking it shows its details
  in the inspector. Without the trim item (no VM disk found) there is no strip.
- **(decided)** Tab and band figures count items by kind, as the terminal's
  sections do: a volume held by a container shows under Images and counts under
  Volumes.
- Each tab keeps its section band, which marks in bulk (`mark_docker_bulk` with
  the keys of the bridge's own shown lines; Volumes refuses with its notice).
- Columns: Name, Size, Frees, Last used (`~` when worked out), Created; no On
  disk. Share bar under the name, tags beside it. Sort by header; it is Docker's
  own sort, as in the terminal. (proposal) Reversing reorders siblings at every
  level.
- Tree: fold arrow and indentation. Layers show their command (cut in the list,
  whole in the inspector) and have no checkbox; their details say a layer goes
  with its image.
- Items Docker would refuse (running container's image, cache in use) are dimmed;
  marking gives the terminal's notice.
- (proposal) One filter for the page, applying to all tabs; tab counts show what
  it keeps. Tab, filter, folds, selection and scroll are kept when you leave and
  come back. The first read decides what starts open, as in the terminal.
- Fold all / Unfold all act as `H` / `L` (layer lists stay folded).
- Rescan reads Docker again.
- Not running, not installed, or still reading: the terminal's message and
  progress.
- (proposal) Same 5000-line cap as the list pages.

### Graph and inspector

Graph: the tab's top-level items by size, treemap or bars or hidden, styled and
linked to the list as on the list pages; a click selects the line. No nesting.

Inspector: everything the terminal's details pane says for the line (image,
container, volume, build record, layer, trim, section), full commands wrapped.
Buttons: "Look inside" (image, volume) and, where an item needs stopped
containers removed first, "Mark the containers it needs" / "Unmark them"
(sends the wanted state to a new session method that takes it;
`docker_mark_needed_by` toggles and stays for `m`).

### Look inside (decided: like "Show in Explorer")

- On image and volume rows the name and its chevron are clickable, and a double
  click on the row goes in, with the same click timing as the list pages. The
  fold arrow only folds. Containers, layers and cache records get no chevron.
- Keyboard (proposal): `Enter` on an image or volume goes in; right and left
  arrows unfold and fold; `Enter` on any other foldable line folds it. This
  differs from the terminal, where `Enter` unfolds first and goes in only when
  there is nothing to unfold; it matches the list pages and the double click.

## 7. The file browser

Styled and moving like the Explorer: breadcrumbs (`Docker` › `volume pgdata` ›
folders), filter, treemap or bars of the folder, columns Name, Size (folders with
everything inside), Modified, share bar, sortable by header, totals line,
"read-only: nothing here can be changed". No checkboxes, safety colours,
selection tray or inspector, and no review from here (as in the terminal).
Treemap: one level, no nesting; boxes use the neutral "caution" colour.

- A folder opens by name, double click or `Enter`; Up, breadcrumbs and "Back to
  Docker" go out. Back returns to the Docker page as it was, **without** reading
  Docker again.
- (proposal) Showing another page from the sidebar closes the browser.
- Loading, empty, filtered-empty and error states (an image without a shell, the
  helper image that cannot be built) read as in the terminal. Rescan lists the
  folder again.

## 8. Bridge

- `PageName::docker`; the browser is a second view of that page, not a sidebar
  entry. A snapshot carries a Docker or browse view only while it is shown.
- `src/bridge/docker.rs` holds the GUI's `DockerView` (folds, sort), tab, filter
  and inspected line, and builds lines from `DockerView::lines`.
- Line ids are hashes of the line key; browse entry and breadcrumb ids hash the
  source and full folder. Both resolve only against what was last sent.
- Commands (names are proposals): `toggle_mark`, `set_fold`, `fold_all`,
  `set_tab`, `set_sort`, `set_filter`, `inspect`, `rescan` extended to Docker;
  new `mark_needed {id, marked}`, `look_inside {id}`, `browse_to {id}` (a folder
  entry or a breadcrumb; Up is the parent's crumb), `browse_back`. The bridge
  builds folder paths itself (`BrowseState::child_dir`); entries are refused
  while a listing is loading.
- The bridge calls `Session::poll_browse` each tick (the terminal's `App` does it
  today; `Session::poll` already polls Docker).
- The browse sort stays in `BrowseState` (one front end per session); its cursor
  and offset are unused by the GUI.

## 9. Gaps in the GUI today that this slice closes

- **Tray:** Docker marks add nothing to `joint_frees` or `tools_up_to`. Show what
  they free inside Docker (`Session::docker_frees`) as its own figure, plus
  "VM disk trim" when marked, never added into the Mac's free space.
  (proposal, in the mockup) With folders marked too, the Mac's figure leads and
  Docker's figure joins the text line, which wraps in a narrow window.
- **Review problems:** shown, but the confirm buttons stay live. Disable them,
  and have the bridge refuse before it opens the native question.
- (proposal, found building the mockups) **Review figures:** the recap counts only
  folders, so a Docker-only review would say "+0 B free after cleaning". Show what
  is freed inside Docker and the number of Docker items there too. The blocker
  line says "(m marks them)", a terminal key: the GUI words it without a key.
- **Finish dialog:** add `Docker.raw`'s size before and after (`vm_disk`).
- **Docker warning** ("Docker still lists …") on the page's status line.
- **Sidebar:** Docker stops being dimmed.

Check with Docker commands: the review (grouped rows, the helper build, the
trim), the native question (it lists every command that runs, 3a's 20-line cap),
working, finish and retry.

## 10. Look and the mockup gate

Same styling **(decided)**: the same global classes and colour tokens as the
Explorer and list pages, night and day. **First task of the plan after the
shared-logic move: clickable mockups** in `gui-web/mockups/` (the three tabs, the
strip, the inspector, a command review with a problem, the browser), built on the
app's own styles. Nothing else of the GUI is built until the owner approves them.

## 11. Testing

- Moved logic: unit tests in `src/docker/`. Before moving anything, add terminal
  render tests for any details pane not covered yet (`tests/render.rs` has layer,
  image, container, volume and cache; check trim and section), so the move is
  shown to draw the same. Cutting to width and glyph mode stay in each front end.
- Bridge: lines per tab match `DockerView::lines`; ids (unknown, old, after a
  reload of Docker); marking, bulk refusal, trim added and declined,
  `mark_needed` twice; folds, filter, sort, reverse; browsing into, out, back
  without a re-read, a stale entry id; review with problems asks no native
  question; finish carries `vm_disk`.
- Playwright (fake transport): each tab, marking, strip, inspector, graph click,
  look inside by name, chevron and double click, folder motion, review with a
  problem disabled.
- `cargo test`, clippy with and without `--features gui`, `smoke_pty.py`,
  `pnpm format`, rebuilt committed `gui-web/dist`.
- By hand in the real window with a real Docker Desktop: the page, looking into a
  volume and an image, the native question for a removal.

## 12. Documentation

`CLAUDE.md` (GUI paragraph, code map), the GUI roadmap, `docs/features.md`,
`known-limits.md`, `development.md` where they speak of the GUI, `CHANGELOG.md`.

## 13. Left to the builder

Type and field names, the Rust shape of the details data, component split, how
the browser reuses `Treemap` and the motion, how line ids are derived.
