# nsh front end: what is left

Tick an item when it is done AND checked against the old terminal app
(`reference/ratatui/`) and the old web page (`gui-web/`). Not wanted:
Cmd+click to mark. Treemap hover tooltip only if nsh has a way to show it.

## Home and Explorer parity
- [x] Home: Enter / click on a biggest folder opens it in the Explorer (`OpenHomeFolder`)
- [x] Home: reminders show the page they lead to ("Time Machine", ...), compact file count, scan spinner, empty-list words (spinner still a plain word)
- [x] Explorer: "← Back to <page>" button when opened from a list page (`explorer.back`)
- [ ] Explorer: treemap hover tooltip (try an nsh popover/tooltip; else leave)
- [ ] Menu bar items of the old Tauri app: nsh gives a default app menu; check About / Hide / Edit / Window on screen
- [ ] Dialogs grow in (the old ones grew over `GROW_TICKS`; nsh Dialog only fades)
- [x] ALL icons, both front ends: sidebar, file/folder/type icons in lists, buttons, reminders (window: the web page's SVGs `gui-web/src/icons.ts`; terminal: the old Nerd Font glyphs `reference/ratatui/glyphs.rs`, with the old `--ascii` fallback)
- [ ] The web fonts (Bricolage Grotesque, Hanken Grotesk)
- [x] TUI: dialog button focus visible on coloured buttons (`<Label>` around the lit one)
- [ ] Window: Dock icon and sidebar icon checked on screen
- [ ] Docs: docs/keys.md, docs/features.md, README for the new keys and pages

## Pages (each: window + terminal, same session calls, checked against old)
- [x] Caches & Projects (sections, groups, tabs for Temporary files and Logs, commands rows, inspector, graph)
- [x] Runtimes (same list component, bulk marks on headers)
- [x] Uninstall (apps, parts, locked rows, shared vendor folders)
- [x] Leftovers
- [x] Time Machine (snapshots, measure, mark all, review command; window version not looked at)
- [x] Docker (items, folds, details, mark needed, trim, VM disk, status; tried in the terminal against a fake socket built from tests/fixtures/docker, the window not looked at)
- [x] Docker file browser (`LookInside`, `BrowseTo`; written, not run: it needs a real Docker to list files)
- [ ] Review: scrolling for more than twelve commands, `CommandsShown` gating, force toggle
- [ ] Dialog kinds the pages use: Manual (elevated move failed), command progress, retry forced

## Release plumbing (last)
- [ ] CI (`.github/workflows/ci.yml`), release.yml, `scripts/package.sh`, `scripts/check-crate.sh` for the one binary; Rust 1.100
- [ ] `scripts/smoke_pty.py` for the new app; CHANGELOG; remove `reference/` and `gui-web/` when the switch is final

## Notes from the list pages
- Window version of the four list pages (checkbox, tabs, group treemap, details) not looked at on screen
- Caches tabs: terminal switches them with `,` and `.` (the old terminal showed all parts in one list)
- Snapshots are built on a thread now (`front/session.rs`): a list's snapshot took 170 ms in a debug build and starved the UI
- Docker: `J`/`K` scroll the details pane (the old terminal's keys) has no command in the bridge yet; the pane clips instead
