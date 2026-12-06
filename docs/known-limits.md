# Known limits and roadmap

**Planned pages:** a Homebrew page, simulator runtimes, Go, Deno and JDKs, and large and duplicate files.

**Uninstall and Leftovers, known gaps** (none of them can delete something it should not; they leave something undone or imprecise):

- `launchctl bootout` is never run. A launch daemon or agent that is moved out keeps running until the next logout or reboot (the elevated script only does `mv` and `chown`; stopping a system daemon needs root too). Next step: add the bootout to the same single password prompt.
- A launch daemon restored from ToBeDeleted comes back owned by you (the move is followed by `chown -R`), and launchd refuses to load a daemon plist that root does not own. Restore would need to give it back to root.
- `port uninstall` normally needs root and is run as you, so it may fail with its own message. The fix is to run it through the same password prompt.
- The apps and leftovers are read once per session. An app installed or removed while the app runs is noticed on the next start (`r` rescans folders but does not re-read the app list), so a just-removed app can briefly look like a leftover.
- An app whose `Info.plist` cannot be read is not listed, and data that might be its is hidden from Leftovers by name. Reading its id with Spotlight (`kMDItemCFBundleIdentifier`) instead would list it.
- A vendor folder shared by several apps counts in each of their totals.
- Some Leftovers groups are SDK or tool data that other software still uses (`com.install4j.installations`, `com.crashlytics.data`). They pass every check (no installed id, idle for 30 days), so check what a group is before you delete it; every group says why it is listed.
- Sizes outside your home folder are plain allocated bytes (no clone accounting), and the real `osascript` prompt, a cancelled prompt and a session without a GUI have been tested only with fakes.
- Other users' folders, other volumes, system and kernel extensions, and receipts in `/var/db/receipts` are not looked at.
- The second whole-branch code review was not repeated after the last round of changes (progress display, preferences files, tags, fold all).

**Temporary files and logs, known gaps:**

- A file opened between the check just before the move and the move itself is not caught. Nothing is corrupted (a move is a rename, the program keeps writing to the moved file), but the space is only freed when it closes.
- A folder with one open file is locked as a whole (a running app's log folder stays locked until it quits); closed files inside it are not offered on their own.
- `lsof` only sees your own processes; files held open by root services are not seen, which is why only entries you own are listed.
- A busy entry at delete time is reported as failed (`in use by X: left where it was`), not as a separate kind of skip.
- Sizes of these entries are measured once and stay until `r`; the folders are read once per session and again on `r` (a whole rescan, which waits for a running scan).

**ToBeDeleted, known gap:** a `manifest.lock` or `manifest.json` that you cannot read at all (a root-owned file with mode 0600, left by a `sudo` run) still makes the list read as empty, because the callers turn the error into an empty list. Next step: show the error instead.

## Desktop app (experimental)

- Releases up to 0.10.0 have no download of it: build it from source. Later ones ship a zip holding the bare program (no `.app`, not signed or notarized), started from a terminal. The Apple Silicon one is built on an Intel machine and never run before it ships.
- It has no graph resizing (the terminal's `[` and `]`), no context menus and no list position (`12/340`); the window scrolls natively. The space breakdown is not shown for protected rows.
- Time Machine has been tested with recorded `tmutil` answers and in a browser, not yet by hand in the real window with real snapshots; nor has the app's opening on Home.
- A cleanup list, a Docker tab or a folder in the file browser shows up to 5000 lines, then says how many more there are; filter to reach them.
- The Docker page and its file browser have been tested with recorded Docker answers and in a browser, not yet by hand in the real window with a running Docker Desktop.
- A review that only moves folders, with no password step, has no macOS alert: the page's own button confirms it, as Enter does in the terminal app.
- The macOS alert names the first 20 commands; the rest are only counted (the review in the window lists them all).
- Not checked by hand in the real window: the Runtimes, Uninstall and Leftovers pages, a double click on an item's name in a list (its second click lands on the Explorer), a review that asks for the password, and click delay while a large home folder is first scanned.
- The macOS alert that confirms an irreversible step names the first 8 paths only. `Return` presses Cancel.
- The alert is a system alert, not a sheet attached to the window, so it can end up behind other windows.
- Quitting from the Dock while a delete runs cannot be cancelled: the window freezes, without progress, until the running move or delete is finished, then the app quits. Force Quit, logout and shutdown can cut it off (section 12 of the GUI design).
