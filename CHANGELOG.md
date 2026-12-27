# Changelog

All notable changes to MacCleanup. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow [Semantic Versioning](https://semver.org/). Add an entry under **Unreleased** with every user-visible change; `cargo release` turns it into the next version's section (see `docs/development.md`).

## [Unreleased]

### Changed

- Native Shell updated to 0.11.0 (no code changes were needed).

## [1.0.1] - 2026-12-25

### Fixed

- A long "Commands finished" or "Run these yourself" dialog ran off the top and bottom of the screen, hiding its buttons. Its list now scrolls (wheel, `j`/`k`, PageUp/PageDown, `g`/`G`) and the title and buttons stay put.

## [1.0.0] - 2026-12-22

### Added

- An Updates tab on the Uninstall page: outdated Homebrew casks (upgraded through the review), App Store apps and apps with their own update feed. The network is used only when you press `u` and agree; `--offline` turns it off.
- Update rows have an **Open app** button, and **Show in Uninstall** (details pane, `Enter` or `l`) selects the app on the Apps tab.
- The Updates tab has a **Check for updates** button.
- A Duplicates page: `u` in the Explorer finds equal files in the folder shown. One copy of each always stays.
- A **Find duplicates** button in the Explorer; **Search everything** (or `u`) on the Duplicates page searches the whole scan, and the page says which folder its results cover.
- Caches & Projects lists more application cache folders, from Kudu's rules (including each browser profile's caches).
- Caches & Projects lists the old versions that Chromium-style browsers keep inside the app, while the app is not running.
- Caches & Projects has an Installers part: disk images, packages and archived apps in Downloads, iCloud Drive Downloads and Mail Downloads. New ones are kept out of bulk marks, open ones are locked.
- Caches & Projects lists cached device firmware, UTM and Tart image caches, the Handoff clipboard cache, and iPhone and iPad backups. Backups are never bulk-marked and need `y`.
- Runtimes lists local AI models (Hugging Face, LM Studio, Whisper, and Ollama, removed with `ollama rm`).
- Runtimes lists Xcode device support older than the newest two per platform, and old versions of the claude, cursor-agent and copilot command-line agents.
- A catalog of cleanup data (Homebrew casks and Kudu cache rules) ships inside the program, with its licence notices in `THIRD_PARTY_NOTICES.md`.
- Uninstall lists the files an app's Homebrew cask names (its `zap` paths and launch items), also for apps Homebrew installed, whose command stays `brew uninstall --cask` without `--zap`. They are never bulk-marked and the review needs `y`.
- Leftovers lists the files of casks whose app is not installed.
- Uninstall finds more of an app's files: crash and diagnostic reports (`~/Library/Logs/DiagnosticReports`, `/Library/Logs/DiagnosticReports`, `CrashReporter`), recent-documents lists, background-download and autosave folders, and the per-app folders of crash-reporting SDKs. Only exact ids and exact program names count.
- Uninstall finds an app's plug-in bundles (preference panes, audio and Internet plug-ins, QuickLook, services, screen savers) by their own bundle id, never by file name.
- An app's installer receipt (`<id>.plist` and `<id>.bom` in `/private/var/db/receipts`) can be removed with the app, as one pair through the password step and restorable from To Be Deleted; nothing else in that folder is offered. If only one file of the pair moves (also in a move that needs no password), it is kept in To Be Deleted even with “move, then empty now”. A receipt id with `+` can be marked too.
- Uninstall tells copies of one app apart: each shows its version and the folder it is in.
- Removing an app bundle also lists, in the review, `lsregister -u <app>` (drops it from Launch Services) and, when the Dock has a tile of it, one `defaults import com.apple.dock -` that removes only that tile followed by one `killall Dock`. They run as you after the move, only for a bundle that is really gone; a failure is one line and stops nothing. A removed helper tool or kernel/system extension adds a "Restart the Mac" line (a launch daemon was already stopped by `launchctl bootout`, so it adds none).
- After removing an app, the finish step says how many other things of that app (its known folders) are still on disk; press `R` to see them on the Leftovers page.
- After a removal the finish step says which of your shell and tool config files (`~/.zshrc`, `~/.gitconfig`, ...) still mention a removed path ("`~/.zshrc` still mentions `/Applications/Foo.app`"). Read-only, text files up to 1 MiB, never shows a line of the file and never edits it.
- Leftovers says "Containers (empty)" for a container of a removed app that holds only its own metadata file; it is moved like any folder.
- Leftovers never lists Homebrew services (`sh.brew.*`, `homebrew.mxcl.*`) or a launch item whose program is on a volume that is not mounted or inside an app that is on disk or installed; items of device-management, endpoint-security, antivirus and VPN vendors are listed dimmed ("remove with the vendor's own uninstaller") and never marked in bulk.
- Uninstall also finds folders called exactly like the app (`Foo Bar` as `FooBar`, `Foo-Bar`, `Foo_Bar`) in Application Support, Caches, Logs and Saved Application State: marked "matched by name", never taken by a bulk mark. Names under five characters and generic words (`Data`, `Cache`, `Shared`...) are never used.
- Uninstall and Leftovers rows say how sure we are: a row that is only "likely" (profile data, an installer's other files, `/usr/local`, a shared app group) shows that word and is never taken by a bulk mark; mark it one by one.
- Uninstall reads the app groups an app's code signature declares (in process, no password) and offers exactly those folders in `Group Containers`; a group not named after the app is kept out of bulk marks and needs `y`. Apple's groups are never offered; an app whose signature cannot be read keeps the name rule.
- Apps an installer receipt names (a real `.app` directly in an `Applications` folder) are listed on the Uninstall page and count as installed for Leftovers, even outside the scanned folders or when Spotlight misses them; the id comes from the app's own `Info.plist`.
- Uninstall labels a Steam shortcut (an `.app` whose launcher opens `steam://run/<n>`): the details say the game's files are Steam's and only the shortcut is removed.
- Two installed apps with the same bundle id (`Xcode` and a beta) remove only their own bundle: no folder named by the id, no launcher payload, no installer-receipt or temp items; the details say another install shares the id.
- Uninstall finds `<id>.stable`, `.beta`, `.nightly`, `.preview`, `.dev` and `.canary` folders in Application Support and Caches.
- Uninstall finds the browser native-messaging manifests (Chrome, Chromium, Edge, Brave, Firefox) whose host program is inside the app.
- Uninstall finds an app's launch agents and daemons by the program they run (inside its bundle, links resolved), whatever the plist is called.
- Uninstall finds the folders named by the ids of an app's own helpers and extensions (`<id>.helper`) in every exact-id place, not only its containers.
- Uninstall and Leftovers list files an installer put in `/usr/local` (kept, with a warning), from its receipt.
- Leftovers lists what the installer receipt of an app that is gone left behind (launch items, shared-folder entries), with the receipt in the reason.
- Uninstall uses an app's installer receipt: launch items and helpers it installed, and the shared folders it wrote into (kept, with a warning).
- Uninstall knows the data folders of Chrome, Edge, VS Code and Spotify: shown as profile data, never bulk-marked, and the review needs `y`.
- Uninstall lists an app whose `Info.plist` cannot be read when Spotlight knows its bundle id.
- Leftovers: data of known shared SDKs (Crashlytics, install4j, Sentry, Segment, Sparkle, Google updaters) is listed with a note and skipped by bulk marks.
- Uninstall and Leftovers find UUID-named containers through the id in their metadata plist.
- Uninstall lists an app's per-user temporary and cache entries (named by its id), locked while a program has them open.

### Changed

- The To Be Deleted page moved from `9` to `0`; `9` is now Duplicates.
- Restoring something that needed your password to remove (a launch daemon, a root-owned app) now asks for the password again and puts it back owned by its old owner, instead of failing with a permission error. A cancelled prompt shows the exact `sudo` commands.
- ToBeDeleted now remembers who owned each item (owner, group, permissions) and whether its move needed the password, so a later restore of a root-owned item can give it back to root. Older entries keep working as before.
- `port uninstall` for a MacPorts app now runs inside the same password prompt as the moves, so it no longer fails for lack of root. It cannot be cancelled once started (the review row says so), and it counts as done only when the app's folder is really gone.
- Removing a launch daemon or agent now stops it first (`launchctl bootout`: a system daemon inside the same password prompt, an agent as you), so it no longer keeps running after its file is gone. A daemon that is still running afterwards is left where it is and the result says so.
- The password step now refuses an item that is not the one the review listed (replaced by another file or a link after the review): it stays where it is and the result says "changed since the review, look again". A batch that fails after some items moved no longer reports those items as failed.
- Finding the folders of the installed apps (Uninstall and Leftovers) runs on the walk pool, one app per task, instead of one app after another; the list keeps its order.

### Fixed

- Leftovers no longer lists data of apps that are still installed: group folders an installed app declares, ids above a resource bundle of an app, DJI Assistant's account file, and anything with a recent file inside. Folders whose id ends in an installed app's name are now listed under that app in Uninstall as "by name".
- To Be Deleted can be moved through with the keyboard in the terminal (`j`/`k`, arrows, `g`/`G`, PageUp/PageDown); `r` restores the line the cursor is on, `D` deletes it for good.
- An app that MacPorts installed (in `/Applications/MacPorts`, owned by root) was not recognised, so Uninstall offered a plain folder move instead of `port uninstall`. The bundle's own `Info.plist` is now asked about, and only an answer naming that file counts.
- `/` and `Cmd-F` focus the filter box on every page that has one (Caches & Projects, Runtimes, Uninstall, Leftovers, Docker, the file browser), not only on the Explorer.
- A folder that was swapped for a link between the review and `y` is now refused ("changed since the review, look again"): its identity is read when the review opens, not when the move starts.
- `r` on the Uninstall and Leftovers pages reads the installed apps again (it used to keep the first list for the whole session).
- Show in Explorer (from any list page) now selects the item and scrolls to it, also in folders with more than 500 entries.
- The list pages no longer walk the folders outside the scanned one (apps, their files, temporary files) again for every update of the list, during a scan or after switching pages. They are read again after `r`, a rescan, or a removal that touched them.
- After a delete, folders are no longer rescanned while commands run or the result is on screen; the scan starts when you close it.
- A message in the window now goes away after five seconds.

## [0.13.1] - 2026-12-20

### Fixed

- The tray (what is marked, and Review) no longer floats over the page and hides its last row: it takes its own room under the page, slides up when something is marked and gives the room back when nothing is. A list that showed its last row still does.
- A `maccleanup` whose terminal went away (the window closed, `ssh` dropped) now ends instead of spinning on the dead terminal and ignoring SIGTERM: SIGHUP ends it at once (a running delete still finishes first), and a quit that SIGINT or SIGTERM asked for but the screen never acted on ends the process after 1.5 s.

## [0.13.0] - 2026-12-19

### Changed

- Native Shell updated to 0.10.1 (about 190 fixes and performance work on every platform; no code changes were needed).
- Dependencies updated (`cargo update`): `serde_json` 1.0.157 fixes three advisories (RUSTSEC-2026-0649, -0650, -0659) and the yanked `serde` 1.0.229 is replaced by 1.0.230.
- The terminal app and the desktop app are now one program drawn by Native Shell (nsh) from the same code: `maccleanup` shows the terminal app, `maccleanup --gui` the window. Install the window with `cargo install maccleanup --features gui`; a plain `cargo install maccleanup` builds no window code. Every page is ported: Home, Explorer (Night/Day theme, treemap with the folder glide, sortable list, marking, the review and delete flow with its dialogs), Caches & Projects, Runtimes, Uninstall, Leftovers, Docker with its file browser, Time Machine and To Be Deleted. The terminal keeps the old keys and footer; `--ascii` swaps the icons for letters.
- Rust 1.100 or newer is needed.
- The window uses the web page's fonts, Hanken Grotesk and Bricolage Grotesque (embedded, SIL OFL 1.1). In the terminal a dialog grows in over about a third of a second, as before; the window's dialogs fade in.
- Progress shows where the old apps showed it: a spinner and a sweeping or filling bar beside the scan, list reads, Docker and Time Machine reads and the delete dialog, a spinner and file count on each folder being counted, a share bar on every Explorer row in the terminal, and "space is being released" on the finish dialog.
- The release's `maccleanup-gui-…zip` holds the same `maccleanup` program built with the window (run it with `--gui`), plus `maccleanup-gui`, a tiny launcher kept for backwards compatibility that runs the `maccleanup` beside it with `--gui` and its other arguments. `cargo install maccleanup --features gui` installs it too.

### Fixed

- Terminal: only one row, menu item or tab is lit at a time (the mouse's last position no longer keeps a second highlight), and `[i]` no longer stays lit after a click.
- Terminal: `Tab` only switches between the menu and the list; the Time Machine check-all band is the keyboard's first stop (`Space` marks every snapshot).
- A review with more than twelve commands scrolls, and the commands can be run once the last one has been shown.
- The details panes scroll (`J`/`K`, the wheel) on every page; the Home legend has colored swatches in the terminal.
- Terminal: clicking a row (or any other clickable thing) no longer leaves a second, brighter highlight on it while the keys move the selection.
- The second question over a dialog ("Yes / No") is its own layer: its own lit button, its own grow-in in the terminal, and the dialog under it no longer lights buttons or takes presses. Closing the question can no longer cancel the commands it just started.
- Terminal: the dialogs that follow each other (review, progress, finish, notes) now stay on screen. A dialog taking over from another used to mount its card on the previous one's finished grow-in, lose it when that clock reset, and never get it back.
- Window: "Run commands" now unlocks (the report that the commands were shown was waiting on a terminal-only clock).
- Window: the Back and Unmark buttons centre their text, the Docker share bar sits under the name, the tabs look like a tab bar with their figures, and marked treemap boxes are hatched like the web page.

### Removed

- The Tauri desktop app, its web page (`gui-web/`) and the old ratatui terminal drawing code: the nsh front end replaces them. The window is now `maccleanup --gui` (build with `--features gui`); `maccleanup-gui` stays as a small launcher.

## [0.12.0] - 2026-12-06

### Changed

- Time Machine: when every listed snapshot is marked (two or more), the review runs one `tmutil deletelocalsnapshots /` instead of one command per date, and says it also takes any snapshot made since the list was read. With fewer marked, each still goes by its date. Same in the terminal and the desktop app.

### Added

- Caches & Projects lists **Temporary files** (`/private/tmp`, the per-user temporary and cache folders, `/private/var/tmp`) and **Logs & crash reports** (`~/Library/Logs`, both `DiagnosticReports`) in both front ends (tabs in the desktop app). An entry a program has open is locked and the row says which program (`in use by Claude`): quit it and press `r`. An entry changed in the last 24 hours, Apple's own caches (`com.apple.*`, `SpeechModelCache`) and locked ones are never taken by a bulk mark. Entries under 1 MiB, sockets, symlinks, pid and lock files, simulator state and anything not yours are not listed. Open files are checked again just before the move.

## [0.11.0] - 2026-12-03

### Added

- Releases ship the desktop app as `maccleanup-gui-vX.Y.Z-<target>.zip` (with a `.sha256`) for Apple Silicon and Intel; the terminal app's downloads are unchanged. The README says how to get both programs from a release, with cargo and from source.
- Desktop app: the result window says what the session has freed, counting up, with confetti; pages fade in. All of it is off with --no-animation or the system's reduce motion setting.
- Desktop app: the Working window says which command is running and for how long, explains a uv lock wait, and the quit warning can open To Be Deleted.
- Desktop app: the Explorer's details say where the space would go (frees now, held by snapshots, shared, saved by cloning), its totals line counts and sizes the folder and shows the files scanned so far, and bars have tooltips.
- Desktop app: keyboard shortcuts (Cmd+1 to Cmd+9 for the pages, Cmd+D to review, Cmd+F for the filter, Cmd+R and Shift+Cmd+R to rescan).
- Home shows how the disk is split (your folder, what snapshots also hold, everything else, free), and its biggest folders and new reminders (Time Machine, Docker, ToBeDeleted) open with `Enter` or a click.
- Desktop app: the Home page (the app opens there) and the Time Machine page: mark and delete snapshots, measure what they hold, with their figures kept apart from the Mac's in the tray and the review.
- Desktop app: the Docker page (a tab each for images, volumes and build cache, and the VM disk above them) with marking, details, review and result, and a read-only file browser to look inside images and volumes.
- Desktop app: Caches & Projects is split into Projects and Tools & caches tabs; after Show in Explorer a button leads back, and a list page is as you left it (filter, details, scroll).
- Desktop app lists: double click an item, or click its name, to show it in the Explorer; a single click shows its details.
- GUI lists: the graph and column headers stay while the list scrolls, the graph can be hidden, and the details panel is wider, laid out in sections and resizable.
- Desktop app: the Runtimes, Uninstall (with when each app was last opened) and Leftovers pages.
- Desktop app: the Caches & Projects page, with marking, folds, sort, filter, progress, a graph of the groups, details of a row and the folders sharing its data, and Show in Explorer.
- Desktop app: Rescan buttons, and a warning when Full Disk Access is missing.
- An experimental desktop app, `maccleanup-gui` (`cargo install maccleanup --features gui`, or from source): the Explorer with a nested treemap (or bars), marking, sort and filter, an inspector, the review and delete dialogs, and a To Be Deleted page, in a night and a day theme, with animated moves between folders (the boxes inside a folder open out into its page, and close again on the way up). Steps that cannot be undone are confirmed in a macOS alert.

### Changed

- Desktop app: the sidebar lists the pages in the terminal app's order, and the To Be Deleted badge counts what waits.
- Desktop app: in the Explorer and Docker's file browser the graph and column headers now stay while the list scrolls, and the graph can be hidden; narrow windows drop the Modified column before names get cut.
- Desktop app: the sidebar says how much was free at start, under what is free now.
- Caches & Projects (terminal app): the graph shows the section under the cursor, not every group on the page.
- `y` on a review that runs commands now waits until the window has finished opening and the end of the list has actually been drawn. `x` (move, then delete for good) waits for the same, so it can no longer run commands you have not seen.

### Fixed

- Desktop app: in the smallest window the Explorer's toolbar, totals and list, and the sidebar, are no longer cut off.
- Changing pages no longer reads anything again: a cleanup list is built once and rebuilt only when the scan changed (a cleanup, a restore from ToBeDeleted, a rescan), and Docker and the snapshots are read once. `r` (Rescan) reads them again; a read that failed is retried on the next visit.
- The summary printed on exit no longer counts what deleted snapshots held as freed "up to"; a snapshot that disappears while it is measured is no longer counted, and a failed listing drops snapshot marks.
- Terminal Home no longer says Full Disk Access is off when it is only some folders that could not be read.
- Desktop app: the result of a delete follows free space while macOS is still releasing it.
- Time Machine: the page's total read as what deleting the snapshots would free. It now says what deleting them frees as far as it is measured, and separately how much of your current files snapshots also hold. A review no longer says an unmeasured snapshot frees "up to 0 B".
- "Move, then empty now" (`x`) in a review no longer goes ahead when Docker would refuse part of it (an image or volume still held by an unmarked container).
- An empty Caches & Projects or Runtimes list says it is still looking for installed tools, not that nothing was found.
- GUI: clicks no longer wait while a scan runs (long lists made the page redraw for longer than the time between updates), and a click on a row that has since moved in the Explorer reaches that row instead of saying it is not in the last list.
- Each section of the cleanup lists now shows what its own marks free (Runtimes, Uninstall and Leftovers sections used to show one combined figure).
- A marked folder outside your home folder (an app in `/Applications`) now counts with its measured size in the "frees" totals and the review, not as the folder entry alone.
- Desktop app: the right-click menu no longer offers "Reload" (text fields keep their own menu).
- Desktop app: the macOS confirmation now lists every command (and the install that runs it, forced ones first), refuses a yes if what would run changed while it was open, and a finished run of commands is no longer called a move.
- Building from source no longer shows Cargo's warning about a redundant `homepage` field.
- Pressing `f` in a review now makes `y` wait until the changed command lines have been drawn to the end again.
- A read-only ToBeDeleted folder (or a lock file left by a `sudo` run) no longer stops the app from starting or makes the list look empty; deleting still needs write access.
- Two copies of MacCleanup running at the same time can no longer lose entries from the ToBeDeleted list.

## [0.10.0] - 2026-11-10

### Added

- Runtimes: each Rust toolchain's extra targets (for example `wasm32-unknown-unknown`) are listed in a new **RUST TARGETS** section, one row per target with its own size, and can be removed one by one with `rustup target remove`. Marking a toolchain removes it with all its targets.
- Prebuilt binaries for Apple Silicon and Intel on each GitHub release.

### Changed

- The minimum supported Rust version is 1.95.
- The crate refuses to build on systems other than macOS, with a clear message.
- `make install` now runs `cargo install --path .`.

## [0.9.0] - 2026-11-10

First public release.

### Added

- Disk explorer: a multithreaded scan with logical and on-disk sizes, what a delete really frees (APFS clones, hard links and Time Machine snapshots taken into account), treemap and bar graphs, fzf-style filter, sorting and mouse support.
- Safe deletion: a review screen before every delete, soft delete to `~/ToBeDeleted` with restore, and honest free-space accounting with a summary on exit.
- Caches & Projects: project build output and tool caches (pnpm, npm, Yarn, Go, uv, pip, Homebrew, Cargo, Xcode and more), with built products kept and tool-owned cleanup commands.
- Docker: images, containers, volumes and build cache with exact sizes, a read-only file browser and a VM disk trim.
- Time Machine: local snapshots with estimated sizes, and deletion.
- Runtimes: Node versions (fnm, nvm) and their global packages, pnpm globals, Corepack, uv Pythons and tools, Rust toolchains, cargo binaries, Android SDK components and iOS simulators.
- Uninstall and Leftovers: installed apps with the folders they leave behind, and leftovers of apps that are already gone.
