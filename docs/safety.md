# Safety

How MacCleanup keeps you from deleting something you need.

- Nothing is deleted without a review screen and a confirmation. The default action is always the reversible one.
- System paths, your top-level user folders, keychains, mail, secrets (`.ssh`, `.gnupg`, `.aws`), Photos libraries and disk images, and the ToBeDeleted folder itself are protected and cannot be marked.
- A folder that contains a protected item (for example `~/.config` holding `gcloud`) cannot be moved or deleted as a whole; the app reports which protected item blocked it.
- Two copies of MacCleanup running at once share one ToBeDeleted list: every change to it is made under a file lock, and if the list cannot be locked nothing is moved.
- Quitting while a delete is running waits for it to finish, and a too-small terminal accepts only `q` / Ctrl-C, so a stray key never acts on a screen you cannot see.
- Tool commands run only after you confirm with `y` (never `Enter`), and only once every command has been drawn on screen (`x`, delete for good, waits for the same). The app never adds a `--force` on its own: you choose it with `f` in the review (shown in red with a warning), or retry with it after a lock failure, and it still goes through the review. A running command can always be cancelled, and everything it started is stopped with it.
- Evidence tiers (`appfiles::Tier`): a bulk mark takes `Certain` parts only; `Likely` and `ByName` parts are marked one by one, whatever page they are on.
- `/usr/local` is offered only for the entries an installer receipt listed (`Policy::allow_outside`, like every outside-home path); the rest of `/usr` stays the system's.
- Profile data (a known app's own folder of logins, history and settings, from `catalog/knownapps.rs`: Chrome, Edge, VS Code, Spotify) is never bulk-marked, shows a warning in the review, and a review that holds one is confirmed only by `y`, like a review with commands. It is still moved to ToBeDeleted, not deleted.
- Build products (a built program, an APK, a bundle, a `dist` folder) are listed as separate rows marked *(kept)*; marking a project or a section never selects them. Caches that may hold offline downloads or saved media (Spotify, Telegram, model caches, sync clients...) are drawn as caution, never as safe, but you can still clear them.
- SDKs and toolchain installs (a Flutter SDK, Node or Rust installs, editor extensions, app bundles) are recognised by their layout and never listed as projects, wherever they live.
- Docker removals (`docker image rm`, `container rm`, `volume rm`, build-cache prune) cannot be undone: they run only after `y` in the review, volumes (which can hold databases) are never taken by a bulk mark, and anything a running container holds cannot be marked.
- The app never asks for, reads or stores your password. Nothing outside your home folder can be marked except what the Uninstall and Leftovers pages found for an app, and never Apple's or the system's. The only admin step is the Uninstall/Leftovers batch described above: macOS's own prompt, after the review, minimal `mv` + `chown` commands built from separate arguments and checked against the protected list just before they run, a launch daemon is stopped with `launchctl bootout` first (a daemon still loaded afterwards is left where it is), and each guarded by an identity check (device, inode, birth time and type read when the item was booked): something swapped in after the review stays where it is and the result says "changed since the review, look again"; if it fails the exact commands are shown for you to run.
- Temporary, per-user cache and log folders: only entries you own, in a folder you can write, are offered, never a root itself, a socket, a symlink or a folder holding a socket. An entry a program has open is locked (the row names the program) and is checked again just before it is moved; if the check cannot be made nothing is offered as free. Entries changed in the last 24 hours and Apple's own caches are never taken by a bulk mark.
- The window follows the same rules as the terminal, from the same code. It names things only by ids from the last picture the app gave it, never a path or a command. A click on a button that needs an explicit yes opens a second question, worded by the session, and only **Yes** or the `y` key gives that yes; the question starts on **No**.

## Installer receipts

`/private/var/db/receipts` is the system's, with one exception: `<id>.plist` and `<id>.bom` of a non-Apple package whose id is plain (letters, digits, `.`, `-`, `_`) (`apppolicy::receipt_file_id`). `Policy` offers such a file only when a page listed that very path (a listed folder never stands for it); the two files are offered only together; the review refuses one without the other; a half-moved pair is reported as failed. The move is the usual `mv` record with its identity key and the restore is `put`; the app never runs `pkgutil --forget`.

## After-removal commands

`lsregister -u`, `defaults import com.apple.dock -` (stdin: the Dock domain read just before, minus the tiles of removed bundles) and `killall Dock` run as the user, never elevated, are listed in the review before `y`, and run only for a bundle that no longer exists when they start. A failure is one line and never blocks the rest.

## The extra targets

The rows outside your usual folders (old browser versions) are offered only by exact path, never through a password step, and asked again by `lsof` before the move. One exception reaches into a protected tree: an installer the Installers list found inside iCloud Drive's Downloads can be marked (that file only). It is kept out of bulk marks and the review says it leaves all your devices.

## The network

The app's own network requests are all in one place: the update check, only when you press `u` on the Updates tab, and only after a question that needs an explicit yes (once per run). It sends the bundle ids of your App Store apps and your country code to `itunes.apple.com`, and requests each app's own feed address. HTTPS only (redirects too), no cookies, no account, the `User-Agent` is `maccleanup`, answers over 4 MiB are dropped. `--offline` removes it altogether. Programs it runs can still use the network, and `--offline` does not stop them: `brew upgrade`, and Docker pulling `busybox:musl` when the helper image is built (volume browsing, the VM-disk trim). `brew outdated` is Homebrew's own program; it is run with its auto-update off. The catalog is never downloaded.

## The rule catalog

Homebrew's cask data and Kudu's cache rules are compiled into the program (never downloaded). They only *name* candidates. A path is used only if it is under `~/Library`, `~/.config`, `~/.cache`, `~/.local/share`, a home dot-folder of 5 characters or more, or one of eight `/Library` folders; has no `..`; has a `*` only in its last part after 5 literal characters; exists; and is not reached through a linked folder. `~/.ssh`, `~/.gnupg`, `~/.aws` and `~/.kube` are never taken, nor anything in the `~/Library` trees `Accounts`, `Calendars`, `CloudStorage`, `Keychains`, `Mail`, `Messages`, `Mobile Documents` and `Safari`. Protected paths, the review and soft delete apply as always.
