# Known limits and roadmap

**Planned pages:** a Homebrew page, simulator runtimes, Go, Deno and JDKs, and large files.

**Updates:** an app behind a login or a dead host is "not checked"; a Sparkle row only says an update may exist; App Store answers ignore the minimum macOS version and may come from the US store; Apple's own apps are not looked up; a cask whose version is `latest` is not listed when its app is known; a running check cannot be cancelled; a removed app keeps its row until the next check.

**Duplicates:** hidden folders, `target`, `build`, `dist`, `vendor`, `venv`, `Pods` and `node_modules` are not searched even when they hold your own files. A folder that holds every copy of a file cannot be marked until you search somewhere else or unmark its copies. A restored copy does not return to its group until the next search, and `r` rescans everything before it searches again.

**Uninstall and Leftovers, known gaps** (none of them can delete something it should not; they leave something undone or imprecise):

- Restoring an item that went through the password step asks for the password again and gives the whole restored tree the owner and group of its top level (single files such as launch daemons are exact; an `.app` that was `root:admin` inside with user-owned children comes back uniformly owned).
- The apps and leftovers are read when you first open the page and again on `R` (rescan everything) while the Uninstall or Leftovers page is shown; showing the page does not read again. An app installed or removed in between is not noticed until then.
- An app whose `Info.plist` cannot be read is listed when Spotlight knows its id (`kMDItemCFBundleIdentifier`); when it does not, the app is not listed and data that might be its is hidden from Leftovers by name.
- The Profile-data warning and `y` gate apply to the exact folder of a known app; marking its parent (`Application Support/Google` from the Explorer) or a folder inside it carries no warning.
- A vendor folder shared by several apps counts in each of their totals.
- Removing an app removes its Dock tile (kept out of ToBeDeleted restores: a restored app does not get its tile back). The Dock edit is a read, edit and `defaults import` of the whole Dock domain; a change made to the Dock in the milliseconds between is lost. The Dock is read on the UI thread at review time and when the move finishes (normally a few milliseconds; a stuck `cfprefsd` would stall the screen up to the 15 s query limit).
- Receipt `.plist`/`.bom` files are not offered (they wait for a manual password-prompt check, plan Task 19). The cask catalog is only as fresh as the release (`scripts/sync-catalog.py`), and drops patterns it cannot bound, such as `~/Library/Containers/*.agilebits.onepassword*`.
- The signature's app groups are read without validating the signature or the team prefix: an app may attach a folder of another vendor named after its own group (listed as likely, needs `y`, never bulk-marked).
- `Containers (empty)`, config-file hints and the leftover count are read-only hints; the count comes from the app's own known folders, and `R` is what lists them on the Leftovers page.
- Leftovers groups whose id is a known shared SDK (`com.crashlytics`, `com.install4j`, `io.sentry`, `com.segment`, `org.sparkle-project`, Google's updaters) are listed as "kept" with a note and are never bulk-marked; mark them one by one if you are sure. Other SDK or tool data that other software still uses is not recognised: check what a group is before you delete it; every group says why it is listed.
- Sizes outside your home folder are plain allocated bytes (no clone accounting), and the real `osascript` prompt, a cancelled prompt and a session without a GUI have been tested only with fakes.
- A receipt only says an app is gone when every bundle it lists sits in `Applications` (or one folder down); an app moved to another volume or renamed by hand may still be judged gone if the pkg id and bundle ids are unrelated.
- Other users' folders, other volumes and system and kernel extensions are not looked at. Installer receipts are read with `pkgutil` (never changed, never `pkgutil --forget`): a non-Apple app's two receipt files (`<id>.plist` and `<id>.bom` in `/private/var/db/receipts`, both present) are offered as "Installer receipt" and move together through the password step; nothing else in that folder is ever offered. A receipt that lists files outside the shared places is not used for them.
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
