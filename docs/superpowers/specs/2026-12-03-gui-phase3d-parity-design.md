# GUI phase 3d: motion and parity

Parent spec: `2026-12-01-gui-design.md` (sections 7 and 8). The owner asked for
this phase and phase 4 to be designed and built without approval stops, so
every choice here is the builder's call.

## Intent

Close what the desktop app still lacks next to the terminal app, add the
confetti, and make sure no motion plays when it is turned off.

## Approaches

| Approach | Trade-off |
|---|---|
| **A. Gap list from `features.md` and `keys.md`; close each gap or record it in `known-limits.md`** | Chosen. Bounded, and nothing is left silently. |
| B. Mirror every terminal key in the page | Single letters collide with typing and are not desktop conventions. Rejected. |
| C. Native menu items for the shortcuts | Discoverable, but each needs a menu event through Rust, and Playwright cannot press them. Rejected for now. |

## The gaps

| # | Gap | Decision |
|---|---|---|
| 1 | The sidebar lists Runtimes before Docker; the terminal's order is Docker, Time Machine, Runtimes | Follow `app::SIDEBAR` |
| 2 | No page shortcuts | `Cmd+1`..`Cmd+9` = sidebar position; `Cmd+D` review; `Cmd+F` filter box; `Cmd+R` rescan the folder (pages without folders: rescan all); `Shift+Cmd+R` rescan all. Nothing while a dialog is open |
| 3 | The badge on “To Be Deleted” gives a size, the terminal a count | Both: `3 · 8.0 GB` |
| 4 | Explorer details lack “where the space would go” | The page asks with the existing `inspect` command; the bridge answers in `explorer.detail` with the same five figures as the list pages, and says when the folder is still being scanned. Files too |
| 5 | Explorer totals lack item count and size; no rising file count while scanning | Add both |
| 6 | Bars in the Explorer and file browser have no tooltip | Native `title`: name, size, on disk, share |
| 7 | The Working window lacks “command N of M”, “running for” and the uv lock hint | Add them; the hint's words move next to `is_lock_wait` so both front ends share them |
| 8 | The quit warning cannot open “To Be Deleted” | A button that cancels the warning, then shows the page |
| 9 | No confetti | CSS pieces in the finish window, 8 s, positions a pure function of the piece number; `aria-hidden`, never takes the pointer; absent with `--no-animation` or reduce motion |
| 10 | Motion switched off is only partly tested | One helper decides; every `element.animate` path goes through it; tests assert `document.getAnimations()` is empty in both cases |
| 11 | Resizing the graph (`[` / `]`), context menus, the `12/340` position | Not built; recorded in `known-limits.md`. The window scrolls natively |

## Constraints

- All `CLAUDE.md` rules; the page still names things only by ids.
- `inspect` stays quick (one `getattrlist` for a file): a copied command is
  harmless.
- No new dependencies.

## Anti-goals

A shortcut that confirms or deletes anything; motion that delays input; a
changed terminal screen.
