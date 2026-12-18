# nsh front end: what is left

Tick an item when it is done AND checked against the old terminal app
(`reference/ratatui/`) and the old web page (`gui-web/`). Not wanted:
Cmd+click to mark. Treemap hover tooltip only if nsh has a way to show it.

## Home and Explorer parity
- [x] Home: Enter / click on a biggest folder opens it in the Explorer (`OpenHomeFolder`)
- [x] Home: reminders show the page they lead to ("Time Machine", ...), compact file count, scan spinner, empty-list words
- [x] Explorer: "← Back to <page>" button when opened from a list page (`explorer.back`)
- [x] Explorer: treemap hover tooltip in the window (an nsh `overlay().hint`: name, size, path; written, never seen on screen). The terminal has none: its boxes are text and its footer is ours
- [ ] Menu bar items of the old Tauri app: nsh gives a default app menu; check About / Hide / Edit / Window on screen
- [x] Dialogs grow in in the terminal (an empty frame grows over 350 ms, then the card; `dialogs::grown`); the window fades, which is accepted
- [x] ALL icons, both front ends: sidebar, file/folder/type icons in lists, buttons, reminders (window: the web page's SVGs `gui-web/src/icons.ts`; terminal: the old Nerd Font glyphs `reference/ratatui/glyphs.rs`, with the old `--ascii` fallback)
- [x] The web fonts (Bricolage Grotesque for display text, Hanken Grotesk for the rest), embedded in `assets/fonts` and registered when the window starts; not looked at on screen
- [x] TUI: dialog button focus visible on coloured buttons (`<Label>` around the lit one)
- [ ] Window: Dock icon and sidebar icon checked on screen
- [x] Docs: README, docs/development.md and docs/keys.md (docs/features.md still describes pages generally; fine)

## Pages (each: window + terminal, same session calls, checked against old)
- [x] Caches & Projects (sections, groups, tabs for Temporary files and Logs, commands rows, inspector, graph)
- [x] Runtimes (same list component, bulk marks on headers)
- [x] Uninstall (apps, parts, locked rows, shared vendor folders)
- [x] Leftovers
- [x] Time Machine (snapshots, measure, mark all, review command; window version not looked at)
- [x] Docker (items, folds, details, mark needed, trim, VM disk, status; tried in the terminal against a fake socket built from tests/fixtures/docker, the window not looked at)
- [x] Docker file browser (`LookInside`, `BrowseTo`; written, not run: it needs a real Docker to list files)
- [x] Review: the body scrolls (`j`/`k`, PageUp/PageDown, `g`/`G`, the wheel); `CommandsShown` is reported once its end is in view, so "Run commands" stays locked until then. Force toggle still to try with a real command
- [ ] Dialog kinds the pages use: Manual (elevated move failed), command progress, retry forced

## Release plumbing (last)
- [x] CI, `scripts/package.sh`, `scripts/check-crate.sh` for the one binary; Rust 1.100 (check-crate was run locally, the workflows have not run on GitHub)
- [x] `scripts/smoke_pty.py` for the new app; CHANGELOG
- [ ] Remove `reference/` and `gui-web/` when the switch is final (and `scripts/make-icons.mjs` stops needing `gui-web`)

## Notes from the list pages
- Window version of the four list pages (checkbox, tabs, group treemap, details) not looked at on screen
- Caches tabs: terminal switches them with `,` and `.` (the old terminal showed all parts in one list)
- Snapshots are built on a thread now (`front/session.rs`): a list's snapshot took 170 ms in a debug build and starved the UI
- Details panes (Explorer, the four lists, Docker) scroll: `J`/`K` and the wheel; a terminal shows `… J/K scroll` while there is more below.

- [x] Progress indicators (spinner, eighths bar, sweeping bar, per-row counting, share bar, delete percent, settling line): `front/progress.rs`, one 100 ms clock that runs only while busy
- [x] `maccleanup-gui`: a tiny launcher binary (needs `--features gui`) that runs the `maccleanup` beside it with `--gui` and its other arguments; in the gui release zip
