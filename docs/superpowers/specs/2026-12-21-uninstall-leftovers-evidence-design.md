# Uninstall and Leftovers: more evidence, a safer password step (milestone 8)

Status: **draft 2026-12-21**, the five open questions were answered by the owner the same day
(D9 to D13 below). A second round of research (six more tools, see "Why" 4) was accepted by the
owner the same day and is work item G and D14 to D16; the cleanup targets, the rule catalog,
the duplicate finder and the app updater that came from it are in their own design,
`2026-12-21-cleanup-targets-catalog-design.md`. Decisions already taken with the owner are in
"Decisions"; everything else is open to change. This builds on
`2026-11-07-uninstaller-leftovers-design.md` (called "the milestone 6 design" below) and
does not replace it. A plan in `docs/superpowers/plans/` comes after this draft is approved.

## Why

Three sources fed this draft:

1. **A read of PureMac** (open source, `github.com/momenbasel/PureMac`, commit `631569b`,
   2026-12-21), the report the owner asked for. It finds files by guessing (normalised names,
   substring matches at three sensitivity levels). We find them by evidence (exact ids, a
   launchd plist whose program is gone, an idle period). Its breadth of locations and a few
   safety details are worth taking; its matching is not (see "Not taken").
2. **The 2026-12-20 follow-up list** (session `c3f9b945`, "what issues were left"): the two
   uninstall fixes to do next are `launchctl bootout` and `port uninstall` through the
   password prompt.
3. **`docs/known-limits.md`**, the "Uninstall and Leftovers, known gaps" list. Several of its
   items share a cause with the two fixes above (the elevated step does only `mv` and
   `chown`) or with the new evidence (receipts are "not looked at").

4. **A read of six more tools** (CleanMyMac from its web pages only, AppCleaner from its page
   only, Kudu, Mole, Pearcleaner and MacOSCleaner from their source; licences below). The
   owner picked the uninstall and leftovers evidence from that list (work item G, and the
   stricter receipt rule in E1).

The milestone 6 design already says that `launchctl bootout` runs first for launch items.
The code never did it. This draft closes that gap and the others that sit on the same
elevated step.

## Decisions (taken 2026-12-21)

| # | Decision |
|---|---|
| D1 | Take the PureMac safety idea: an **identity check inside the elevated script** (work item A). |
| D2 | Add the **missing locations** for an app's files (work item B). |
| D3 | Add **UUID-container evidence** from the container's metadata plist (work item C). |
| D4 | Add a small **table of known data folders** for large apps, with anchored id matching (work item D). |
| D5 | Add **`pkgutil` receipts** as evidence for both pages (work item E). |
| D6 | Do the **two uninstall fixes** of 2026-12-20 and the daemon-ownership gap (work item A). |
| D7 | Fold in the other **open known-limits items** that fit (work item F). |
| D8 | **No persistent "always ignore" list** for leftovers. Not wanted for now. |
| D9 (Q1) | `port uninstall` runs **in the same password batch** as the moves (one prompt, no live output, no cancel once started). |
| D10 (Q2) | A **stale receipt with nothing else left is listed** as its own Leftovers row. |
| D11 (Q3) | Receipt paths under **`/usr/local` are offered**, but **listed separately, with a warning, and default "kept"** (never selected by a bulk mark, markable one by one). See E4. |
| D12 (Q4) | The holding manifest **does not store owner and mode, so it must start to** (the owner suspected so; the code confirms it). See A4. |
| D13 (Q5) | A review that holds a **Profile data** row is **confirmed only by `y`**, like commands and irreversible actions. |
| D14 | **Receipts: the strict rule first.** What a receipt adds to an app is limited to paths named by the bundle id (E1); other top-level paths from the receipt are offered separately and kept by default (taken from Mole). |
| D15 | Take the **uninstall and leftovers evidence** found in Kudu, Mole, Pearcleaner and MacOSCleaner, except the Intel/iOS/PlayCover badges and the auto-trigger watcher (work item G). |
| D16 | The **rule catalog**, the other cleanup targets, duplicates and the app updater are designed apart (`2026-12-21-cleanup-targets-catalog-design.md`). |

## Goals

- Find more of what an app really leaves, without lowering the bar for what is offered:
  a path is offered only when an exact id, an exact name, a receipt or a known-app rule
  names it.
- Make the one password prompt do everything a removal needs (stop the launch item, move,
  run the manager's uninstall) and make it refuse an item that changed after the review.
- Nothing new can delete something it should not. Every new rule has a test in a
  `tempfile` sandbox (sandbox tests never touch real user data).

## Non-goals and "Not taken" from PureMac

- **Substring matching** of names (`contains`). Their issues #50 and #51 (removing a web app
  also removed a CLI tool's config) are the cost. "When unsure, list nothing" stays.
- **Searching `~/Documents`, `~/Desktop`, `/private/tmp`, `/usr/local/*`** by app name. It can
  offer the user's documents.
- **"Deep" matching by company name or team id.** Every `com.google.*` app would match every
  Google folder. (In PureMac the entitlement and team-id inputs are never filled in,
  `AppState.swift:1183` passes `nil`, so that level is dead code anyway.)
- **Their orphan scan** (narrower than ours, caches and logs only), **language-file stripping
  and universal-binary thinning** (they re-sign app bundles: notarisation and Sparkle updates
  break, SIP refuses), and **the hard-coded telemetry-SDK cache folders** (`com.crashlytics`,
  `Sparkle`, `Segment`, `Sentry`, ...). Those are shared SDK data other software still
  uses; see F4, where we do the opposite.
- **Kernel and system extensions, other users' folders, other volumes.** Still not looked at.
- **From the second round (not taken):** Mole's CLI never deletes system-level remnants (it only
  lists them), which is the opposite of our one-prompt design; Pearcleaner keeps the sudo
  password in the Keychain (our "never read or store a password" rule stands);
  MacOSCleaner's "soft quit the app first" (we refuse a running app and say so; an optional
  "quit it for me" can come later); a background watcher that cleans when an app lands in the
  Trash (a TUI is not always running; G13 rescans after a review instead); badges for
  Intel-only, iOS and PlayCover apps; the startup-items page, maintenance tasks, malware,
  privacy and TCC tools, a journal and JSON output (owner: none needed).
- **Login and background items** (`sfltool dumpbtm`). Needs root and its format is not a
  stable interface. Stays an information line in the details pane when an app names one.

## Work items

### A. The elevated step: identity guard, bootout, manager commands, root ownership on restore

Today `elevate.rs` has one constant AppleScript that builds, per item,
`/bin/mv -- <from> <to> && /usr/sbin/chown -R <user> <to>`. `validate` re-checks paths
(absolute, no `..`, not `Protected`, destination is a holding slot) and `move_all`
canonicalises each item's parent folder first.

**A1. Identity guard (D1).** Between the review and the moment the user types the password
a path could be swapped (a symlink, a different folder). Before the prompt, the Rust side
reads an identity key per item and passes it as one more `argv` item. The script checks it
before it moves:

```sh
[ "$(/usr/bin/stat -f '%d:%i:%B:%HT' "$from")" = "$key" ] && /bin/mv -- "$from" "$to" && ...
```

- The key is **device, inode, birth time, file type** (`st_dev`, `st_ino`, `st_birthtime`,
  type bits). PureMac also includes size and mtime; we do not, because a folder's size and
  mtime change whenever anything inside it is written (a running helper touching its cache
  would refuse the item for no reason). The guard is about *which object*, not *what is in it*.
- `lstat`, never `stat`: a symlink swapped in has a different inode and type and is refused.
- A refused item stays where it is and the review's result says "changed since the review,
  look again". It is a new outcome next to moved, cancelled and failed. The caller still
  trusts the filesystem (item gone from its place and present in the slot), not the script's
  printed report; the report only words the failure.

**A2. A record per item instead of a pair (D6).** To carry more than `mv`, each item becomes a
record of four `argv` items: `op`, `a`, `b`, `key`. The script is still constant, the data is
still never spliced into script text, and every value still goes through `quoted form of`.
The script knows a fixed set of ops and ignores any other:

| op | `a` | `b` | does |
|---|---|---|---|
| `bootout` | launchd target `system/<label>` | (unused) | `/bin/launchctl bootout <a>`; a failure is reported, it never stops the batch |
| `mv` | from | holding slot payload | identity check, then `mv`, then `chown -R <user>` (as today) |
| `put` | holding slot payload | original path | restore of a root-owned item: refuses if `b` exists, `mv`, then `chown -R root:wheel` |
| `run` | pinned program (`port`) | package name | `<a> uninstall <b>` |

Rust validates before the call, and the list is deliberately short:

- `bootout` is in the batch **only for `/Library/LaunchDaemons` items**. Its target must match
  `^system/[A-Za-z0-9._-]+$`; the label is read from the plist's `Label` key (the file is read
  as a plist, never run), not from the file name. Launch **agents** (`~/Library/LaunchAgents`
  and `/Library/LaunchAgents`) need no root: `launchctl bootout gui/<uid>/<label>` runs as the
  user, before the folder moves, through the normal tool-command path.
- `run`: `a` must equal one of the program paths `appmgr::Managers` resolved (for example
  `/opt/local/bin/port`), `b` must pass the existing `safe_name`, and `a` must not be a
  symlink. Homebrew is not run as root (it refuses) and stays a normal tool command.
- `put`: `a` must be a holding slot payload, `b` must be under an allowed root and pass
  `Policy` as `mv` does.

If `bootout` fails the item is still listed and still markable. The file is moved anyway only
if the target process is not running (the milestone 6 rule, now enforced).

**A3. `port uninstall` through the prompt (D6, D9; fix 2 of 2026-12-20).** Today the command
runs as the user and normally fails. It becomes a `run` record in the same batch, after the
`mv` records, so there is one prompt per review. Decided consequences: the run cannot show
live output or be cancelled mid-way (`osascript` hands the whole batch to the system), so its
review row says "asks for your password, cannot be cancelled once started"; its command row
in the review's command list is shown as done by the password step, and its result comes from
the script's printed line plus a check that the app's bundle is gone (the filesystem, not the
report, decides). The review already needs `y` when any command is in it.

**A4. Restore gives root-owned items back to root (D6, D12).** Read on 2026-12-21
(`src/softdelete.rs`, `src/session/flow.rs:221`):

- `HeldItem` holds `id`, `original`, `held_name`, `size`, `disk`, `deleted_at`. **No owner,
  group or mode.** The elevated move ends with `chown -R <user>`, so the original owner is
  lost at the moment of the move.
- `Holding::restore` is a plain `fs::rename(payload, original)` run as the user. For an
  original inside a root-owned folder (`/Library/LaunchDaemons`, `/Library/PrivilegedHelperTools`,
  `/Applications` when root-owned) that rename is refused by the OS, so a restore of such an
  item **fails** with a permission error (this is stronger than `known-limits.md`, which says it
  comes back owned by the user; the code was read, not run, so the manual test list checks it).
  An item that did restore in a user-writable folder is correct as it is.

So the feature is required. Changes:

- `HeldItem` gets three `#[serde(default)]` fields: `uid`, `gid` and `mode` of the item's
  **top level**, read with `lstat` in `reserve` before the move, plus `elevated: bool` (true when
  the move needed the password). Old manifests deserialize with `elevated = false` and restore
  exactly as today. A new field never changes the file format for older builds' reading
  (unknown fields are ignored by serde; a downgrade loses only the owner).
- `restore`: when `elevated` is true and the original's parent is not writable by the user,
  the session asks the `Elevator` for a `put` (A2): `mv`, then `chown -R <uid>:<gid>` of the
  moved tree with the recorded top-level values, behind a review-style dialog that says it asks
  for the password. If the prompt is cancelled, the existing manual-commands dialog shows the
  exact `sudo mv` and `chown` lines.
- Approximation to accept: a restored **tree** gets the top-level's `uid:gid` for everything
  inside. Single files (launch daemons, helper tools, preferences, receipts) are exact; an
  `.app` that was `root:admin` inside with user-owned children comes back uniformly `root:admin`
  or `root:wheel`, which is how installers leave it. Recorded as a known limit.
- `delete_forever` and `empty_held` are unchanged (the payload is user-owned after the move).

### B. Missing locations for an app's files (D2)

Each location is found by an exact rule and goes through the existing `AppPart` list, so
bulk marks, the review, `Policy`, and "a mark belongs to the path" apply unchanged. Where a
folder is already listed by the Temp or Logs sections (milestone 7) it shows in both places
and a mark on one shows on the other.

| Location | Rule (all exact) | Outside home | Notes |
|---|---|---|---|
| `~/Library/Logs/DiagnosticReports`, `/Library/Logs/DiagnosticReports` (and `Retired`) | file name starts with `<exe>_` followed by a date (`\d{4}-\d{2}-\d{2}`); `<exe>` is `CFBundleExecutable` of the app or one of its nested helpers | the `/Library` one | files here are `.ips`, `.crash`, `.diag`. Seen on this Mac: `ArtCraft Launcher_2026-12-16-203839_Kratos.diag` |
| `~/Library/Application Support/CrashReporter` | `<exe>_<36-char UUID>.plist` (the UUID is the machine's) | no | seen: `2.1.206_FA4B16EA-...plist` |
| `/Library/Application Support/CrashReporter` | same | yes | |
| per-user cache and temp (`DARWIN_USER_CACHE_DIR` `C`, `DARWIN_USER_TEMP_DIR` `T`) | entry named exactly `<id>` or `<id>.<something>` (anchored, see D) | yes, under `/private/var/folders/..` | roots come from `tempfiles::temp_roots` (one `confstr`). These are found through the temp rules (user-owned, writable, no socket/symlink/FIFO, `lsof` lock) and **never elevated**: the same `Policy::is_temp_entry` rule applies. A locked entry is shown locked, as in Temporary files |
| `~/Library/Application Support/com.apple.sharedfilelist/com.apple.LSSharedFileList.ApplicationRecentDocuments` | `<id lowercased>.sfl2` or `.sfl3` | no | seen: `com.anthropic.claudefordesktop.sfl3` |
| `PreferencePanes`, `Internet Plug-Ins`, `Services`, `Screen Savers`, `QuickLook`, `Spotlight`, `Components` (home and `/Library`) | a bundle whose own `CFBundleIdentifier` equals the app's id or starts with `<id>.` | the `/Library` ones | evidence is the plist inside, not the file name. A standalone plug-in with no app is **not** a leftover group in this milestone (it would also have to enter the installed index) |
| `/private/var/db/receipts/<pkgid>.{plist,bom}` | work item E | yes | |
| `~/Library/Caches/com.apple.nsurlsessiond/Downloads/<id>` | exact id | no | background-download leftovers of the app (Mole) |
| `~/Library/Application Support/Autosave Information/<id>` and `~/Library/Autosave Information/<id>` | exact id | no | |
| `~/Library/Input Methods/<x>.app`, `~/Library/Audio/Plug-Ins/{Components,VST,VST3}` and `/Library/Audio/Plug-Ins/..`, `Digidesign` | a bundle whose `CFBundleIdentifier` equals the app's id or starts with `<id>.` | the `/Library` ones | same evidence rule as the plug-in row above |
| `~/Library/Caches/com.plausiblelabs.crashreporter.data/<id>`, `~/Library/Caches/com.crashlytics.data/<id>`, `~/Library/Caches/<id>.ShipIt`, `~/Library/SyncedPreferences/<id>.plist` | exact id (the per-id subfolder of a shared SDK folder, never the SDK folder itself, see F4) | no | Mole #1736. `com.plausiblelabs.crashreporter.data/unity.CampoSanto.Firewatch` exists on this Mac |

Not added: `/Library/Extensions` (kernel extensions, see Not taken), `/Users/Shared` (the
Spotlight list already finds launcher `.app` bundles there), `/usr/local/*` (Homebrew's, plus
open question Q3).

### C. UUID-named containers (D3)

`~/Library/Containers/<UUID>/.com.apple.containermanagerd.metadata.plist` holds
`MCMMetadataIdentifier`, the bundle id the container belongs to. Read as a plist (never run
anything), it gives:

- **Uninstall:** a UUID container whose identifier equals the app's id (or an id of one of its
  nested helpers) joins the app's group.
- **Leftovers:** a UUID container whose identifier passes the same leftover checks as a named
  one (id-shaped, no installed app with that id or a same-vendor longer id, not Apple's, idle
  30 days, nothing running from it) becomes a leftover group. The reason line says
  "container metadata names com.x.y".

Measured on this Mac: **1 UUID-named container among 904** in `~/Library/Containers`
(its identifier was `net.openvpn.connect.app`). The value is small here; it is cheap, exact
and fits the "positive evidence" rule, which is why it is in. It is also the first leftover
evidence that does not depend on the folder's name being an id.

### D. Known data folders for large apps (D4)

`BIG_VENDORS` (`com.google`, `com.microsoft`, `com.adobe`, `org.mozilla`, `com.jetbrains`) never
attach a vendor-wide folder, which is right: `Application Support/Google` belongs to Chrome,
Drive, Earth and others. The cost is that an app's own data one level down is never found
(on this Mac `Google/Chrome`, `Google/Chrome for Testing`, `Google/Chrome-headless` and
`Microsoft Edge` exist). PureMac solves this with a per-app rule table; ours is smaller and
data-only.

- A new module `catalog/knownapps.rs` holds a constant table:
  `{ id, folders: &[(base, relative)] }` with `base` one of `~/Library`, `/Library`. Every folder
  is an **exact relative path**; there are no search terms and no include/exclude words (those
  are what make PureMac's table collide).
- The table key is matched with the **anchored** rule: the app's id equals the key, or starts
  with `<key>.`, or ends with `.<key>`; never a substring. (`com.evil.jetbrainsapp` must not
  reach the `jetbrains` entry.) A folder is added only if it exists and the app's id matched.
- Names and ids must be 5 characters or more before they are used (the `s-s-h` case).
- A row from this table is tagged **Profile data** and carries a `warn` line in the review
  ("holds saved passwords, sessions and bookmarks"), like a running-simulator `warn` but
  without refusing. It is never part of a bulk mark. **A review holding one is confirmed only
  by `y` (D13):** `Session::confirm` refuses `Consent::DefaultKey` for it, the same rule that
  covers commands, irreversible and delete-forever reviews, and both front ends get it from the
  review's own flag, not from a key map.
- It can never bring in a vendor folder, a dotfile or anything under `~/Library` itself.
- Seed candidates, **each to be verified on a real Mac and covered by a test before it ships**:
  Chrome (`Application Support/Google/Chrome`, `Caches/Google/Chrome`), Edge
  (`Application Support/Microsoft Edge`), Brave (`Application Support/BraveSoftware/Brave-Browser`),
  Firefox (`Application Support/Firefox`, `Caches/Firefox`), Arc (`Application Support/Arc`,
  `Caches/Arc`), Zoom (`Application Support/zoom.us`), Slack, Discord, VS Code
  (`Application Support/Code`), Spotify. Seen present on this Mac: Chrome, Edge, Brave, Arc,
  VS Code, Spotify. Channels (Beta, Canary) are separate entries, not wildcards.

### E. `pkgutil` receipts (D5)

macOS keeps a receipt for every `.pkg` install in `/private/var/db/receipts/<pkgid>.plist`
and `<pkgid>.bom`. `pkgutil` reads them. This is the one source that lists, exactly, what an
installer put on disk, including files whose names carry no bundle id.

**What `pkgutil` gives (checked on this Mac, 2026-12-21):**

- `pkgutil --pkgs-plist` lists receipt ids. 190 ids, 123 of them not `com.apple.`.
- `pkgutil --pkg-info-plist <id>` gives `install-location` (for example `Applications/` or
  empty), `install-time`, `pkg-version`, `volume`.
- `pkgutil --files <id>` lists the installed paths, relative to `install-location`
  (VirtualBox: 517 entries, `VirtualBox.app/Contents/...`). `--only-dirs` and `--only-files`
  exist.
- `pkgutil --file-info <path>` printed **no** owning package for an app that has a receipt
  (Edge, VirtualBox). It is not reliable; we use `--files` only.
- A receipt survives the app being dragged to the Trash. That is the point of the second use.
- **Speed.** A `pkgutil` call is about 0.1 s of start-up (190 calls took 17.8 s, 123 `lsbom`
  calls 9.6 s). Reading every receipt is a background job, run on the discovery thread with
  a few in parallel and read once per session (the "pages read once" rule), through the
  `CommandRunner` so tests use `FakeRunner` and fixtures in `tests/fixtures/pkgutil/`.
  For Uninstall, one app needs only `--pkgs-plist` (0.1 s) plus `--files` of the receipts that
  could belong to it.
- **Removing a receipt.** `pkgutil --forget <id>` needs root. The receipt's two files
  (`.plist`, `.bom`) are plain root-owned files in a folder with no SIP flag
  (`ls -ldO` shows none). So the receipt is moved like any other root-owned item, as one
  group of two paths, through the same `mv` op. That keeps it **restorable** from ToBeDeleted
  (`pkgutil --forget` is not), and needs no new op. *To be proved with the real prompt before
  release.*

**E1. Uninstall page: what an app's receipt adds.** A receipt belongs to an app when its
`--files` list contains the app's bundle (`<install-location>/<name>.app`) at the path we found
it, or it has the same id as the app. For such a receipt:

- **Strict part (D14, from Mole's `receipt_payload_path_is_allowlisted`).** Only these paths from
  the receipt join the app's group as ordinary parts: `/Library/LaunchAgents/<id>*.plist`,
  `/Library/LaunchDaemons/<id>*.plist`, `/Library/PrivilegedHelperTools/<id>*` (name starts
  with the app's id or one of its nested helper ids, at an id boundary: `<id>` followed by end
  of name, `.` or `-`), and the bundle itself. A receipt whose own id does not start at an id
  boundary of the app's id is not used for the strict part.
- **Other paths** the receipt lists (`Support folder`, `Preference pane`, `Frameworks`, ...) that
  lie in an allowed root (`/Applications`, `/Library/{Application Support, Preferences,
  PreferencePanes, Internet Plug-Ins, Caches, Frameworks}`, `/Library/Java/JavaVirtualMachines`)
  are offered as a **second part, "Other files this installer put down"**, `kept` by default
  (skipped by every bulk mark, markable one by one, with the "may be shared" warning), the same
  shape as E4. This is what keeps the finding of the MAMP and kvpnclient cases while the default
  stays exactly as strict as Mole. Everything else in the receipt (fonts, shared frameworks)
  is **not** offered.
- a path that another receipt which is *not* part of the same app also lists (a shared
  vendor folder such as `/Library/Application Support/Microsoft`) is skipped and only
  counted as "shared" in the details pane, as for vendor folders today.
- the receipt (`.plist` + `.bom`) joins as the last part, label "Installer receipt".
- Why it matters here: Chrome's updater daemon (`com.google.pkg.Keystone`), a VPN client's
  preference pane (`com.kerio.control.kvpnclient.pkg` and `/Library/PreferencePanes/KVpnClient.prefPane`),
  MAMP or Wireshark helpers, are found by what the installer *recorded*, not by whether
  their names start with the bundle id.
- the app's `owner` field gets `pkg:<id>` as another value next to `macports` and `brew`,
  shown in the details pane ("installed by package <id> on <date>").

**E2. Leftovers page: a stale receipt as positive evidence.** A receipt is **orphaned** when
all of these hold:

1. it is not `com.apple.*`, is on volume `/`, and its `--files` list names at least one
   `.app` bundle (a receipt without a bundle, such as fonts or command-line tools, is never
   judged: absence cannot be proved);
2. **every** such bundle is missing at `<install-location>/<name>.app`, **and** the installed
   index (Spotlight and the three roots) has no app with that bundle's id or file name, so an
   app moved to `~/Applications` is not a leftover;
3. the usual checks hold for each surviving path: not protected, no running process from it,
   idle 30 days, in an allowed root (or E4's `/usr/local` rule), not listed by another receipt
   that is not orphaned.

The group is the receipt plus whatever of its top-level paths still exists (a launch
daemon, a helper tool, a support folder). The reason line: "receipt `<id>` installed
`<bundle>` on `<date>`; the app is gone". The group is **listed even if nothing of it
survives but the receipt (D10)**: it is small, it keeps the receipt list honest, and it is the
only trace of an app dragged to the Trash.

Measured on this Mac with the simplest form of rule 2 (path only, without the installed
index): **47 of 123** non-Apple receipts name an app bundle, and **17 of those 47** have every
bundle missing (Popcorn Time, MAMP and MAMP PRO, Wireshark, NetAura, Xamarin Profiler,
Intel Power Gadget, FxFactory, Tracking Time, two Microsoft Teams, ...). Some are certainly
installed elsewhere or replaced (Tailscale, Telegram), which is exactly what the index check
in rule 2 is for; the real number must be re-measured when this is built.

**E4. `/usr/local` paths from a receipt (D11).** Installers put command-line tools, libraries
and whole vendor trees under `/usr/local` (SIP does not protect `/usr/local`; Homebrew on Intel
also lives there). Rule:

- Offered only for a path **the receipt lists** that is (a) a file or symlink directly inside
  `/usr/local/{bin,sbin,etc,lib,include,share,opt,var}`, or (b) a folder directly inside one
  of those or directly under `/usr/local` that is not a standard name (`/usr/local/mysql-8.0`).
  Never `/usr/local` or a standard subfolder itself.
- Never a path that is Homebrew's: `Cellar`, `Caskroom`, `Homebrew`, `Frameworks`, any symlink
  whose target is inside `Cellar`, or anything `brew` (when present) reports as an installed
  formula's file. A path another receipt or installed app also lists is skipped as "shared".
- They form a **separate part of the group** labelled "Installed outside the usual folders
  (`/usr/local`)" with a warning line ("may be shared with other tools; check before you
  delete"). Those parts are **`kept` by default** (`TRow::kept`, skipped by every bulk mark,
  like build products) and markable one by one. They need the elevated step when root-owned
  and take the same `Policy`/`validate` checks, with `/usr/local` added as an allowed root only
  for receipt-listed paths.

**E3. What stays out.** Receipts for things with no bundle (Node, .NET shared frameworks, JDKs
without a `.app`, fonts, `Keystone`) are not judged on the Leftovers page. A JDK or .NET shared
framework removal belongs to the planned "Go, Deno and JDKs" page, which can reuse the same
receipt reader.

### F. Open items from `known-limits.md` and the follow-up list (D7)

| # | Item | What changes |
|---|---|---|
| F1 | `launchctl bootout` never runs | A2 |
| F2 | `port uninstall` runs as the user | A3 |
| F3 | A restored daemon comes back owned by the user | A4 |
| F4 | SDK and tool data listed as leftovers (`com.install4j.installations`, `com.crashlytics.data`) pass every check | A short constant list of **shared SDK ids** (`com.crashlytics`, `com.install4j`, `io.sentry`, `com.segment`, `org.sparkle-project`, `com.google.SoftwareUpdate`, `com.google.Keystone`, ...). A group whose id matches one is listed **dimmed with its reason** ("shared SDK data other software may use") and is not markable in bulk; each is still markable one by one. This is the inverse of PureMac, which treats those folders as app files |
| F5 | The app list is read once per session, so a just-removed or just-installed app is wrong until restart | `rescan_everything` (`r`/`R`) also restarts apps discovery (`start_apps_discovery`); the Uninstall and Leftovers pages show "reading apps" while it runs. The "pages read once" rule stands: only an explicit `r` reads again. Also, when the review removes an app bundle, its id leaves the installed index at once |
| F6 | An app whose `Info.plist` cannot be read is not listed, and its data is hidden from Leftovers by name | read the id with `mdls -name kMDItemCFBundleIdentifier` for that bundle, once, on the discovery thread; if that also fails the app stays hidden and its name is added to `index.unreadable` as today |
| F7 | The real `osascript` prompt, a cancelled prompt and a session with no GUI are tested only with fakes | Not a code change: a manual test list in "Tests" for the new script |
| F8 | "`/var/db/receipts` not looked at" in `known-limits.md` | removed from the list by E |

Left as they are and noted in `known-limits.md`: a vendor folder shared by several apps is in
each of their totals; sizes outside home are plain allocated bytes; the second
whole-branch code review is still owed (this milestone's work is the next natural point to
do it).

### G. Evidence taken from other tools (D15, second round, 2026-12-21)

Sources: Mole `lib/core/app_protection.sh`, `lib/uninstall/*`, `lib/core/pkg_receipts.sh`
(GPLv3: ideas only, no code), MacOSCleaner `Domains/Uninstaller` (GPLv3 + Commons Clause:
ideas only), Pearcleaner (Apache-2.0 + Commons Clause: ideas only), Kudu (MIT, no macOS
uninstaller). Every item keeps the rules in "Safety summary".

| # | Item | Rule |
|---|---|---|
| G1 | **Receipts feed the installed index** (Mole, Pearcleaner's PKG manager) | the same reader as E: every non-Apple receipt whose `--files` names an `.app` that exists at `<install-location>/<name>.app` adds that bundle (its id from its own `Info.plist`) to `InstalledIndex`, even outside the three roots and when Spotlight misses it. Fewer false leftovers, and E2's "installed elsewhere" test uses the same data. Background job, read once per session (E's speed rule); no disk cache in the first version (`shortcut:` re-read each session) |
| G2 | **Sibling guard** (Mole) | when two or more installed bundles share one bundle id (`Xcode` and `Xcode-beta`, `iTerm2` and a beta), the plan of each is the bundle plus its own `Contents` only: no id-named folders, no launcher payload, no crash reports, no receipt parts. The details pane says "another install shares this id". Check `appfiles::parts_of`'s `siblings` first: its `shared` test at the vendor-folder step is not the same as a same-id guard |
| G3 | **Entitlement-attributed group containers** (MacOSCleaner) | Uninstall only in this milestone: read the app's `com.apple.security.application-groups` entitlement (**in process with the `security-framework` crate, no subprocess** (owner); read its current docs first; if it does not work well on a real Mac, fall back to `codesign -d --entitlements :-` through `CommandRunner`) and attach a `Group Containers/<name>` entry whose name is exactly in that list. Exact, and it replaces the "strip the team id and compare names" step where the entitlement is readable. Leftovers keeps the name rule (reading 142 apps' signatures costs seconds) |
| G4 | **Native-messaging manifests** (Mole) | `NativeMessagingHosts/*.json` in the browsers' Application Support folders (Chrome, Chromium, Edge, Brave, Firefox under `Mozilla/`; home and `/Library`): a manifest belongs to the app when its JSON `path` resolves (`canonicalize`) inside the app bundle. Regular file, not a symlink, 64 KiB at most, parsed in Rust (`serde_json`), never shell-parsed |
| G5 | **Launch items owned by program path** (Mole) | Uninstall: a plist in `~/Library/LaunchAgents`, `/Library/LaunchAgents` or `/Library/LaunchDaemons` whose `Program` or `ProgramArguments[0]` resolves inside the app bundle belongs to the app whatever its label. Reuses the plist reader the Leftovers "program gone" rule already has. A `/Library` one goes through A2's `bootout` first |
| G6 | **Embedded ids** (Mole) | the ids of the XPC services, extensions and helper apps inside the bundle (our index already takes nested helper ids) are used for every exact-id location in B and for the container lookups. Check that `parts_of` uses them for `Containers`, `Group Containers`, `Application Scripts` and not only `Caches`/`Preferences` |
| G7 | **Guarded name variants** (Mole, MacOSCleaner) | **Uninstall page only** (owner). The exact name set is widened to the forms of the bundle's own names, never to a substring: `CFBundleName`, `CFBundleDisplayName`, the file name without `.app`, each also with spaces removed, spaces to `-` and spaces to `_`; and a trailing version number removed only when `CFBundleName` itself lacks it (`Alfred 4` -> `Alfred`). Places: `Application Support`, `Caches`, `Logs`, `Saved Application State` only; 5 characters at least; a short generic-word list (`Library`, `Data`, `Cache`, `Shared`, `Common`, `Support`, `Resources`) is refused. A variant match is **`kept` by default** and says "matched by name" in the details. No top-level dot-folders (`~/.foo`) except through D's table |
| G8 | **Channel words** (Mole) | an `Application Support`/`Caches` folder named `<id>.<channel>` with `<channel>` from the closed list `stable`, `beta`, `nightly`, `preview`, `dev`, `canary` belongs to the app (Qoder: `com.qoder.app.stable`). The sibling-channel data of an app that is not installed is already found by Leftovers' exact-id rule |
| G9 | **Steam shortcuts** (Mole) | an `.app` whose launcher script opens `steam://run/<n>` is labelled "Steam shortcut"; its size is the shortcut's, and the details say the game's files are Steam's. Never offers Steam's own folders. Same detection style as the Fusion launcher payload |
| G10 | **Config-reference hint** (Mole) | after a removal the finish step reads (read-only) a short list of files in the home folder (`.zshrc`, `.zprofile`, `.bash_profile`, `.config/fish/config.fish`, `.gitconfig`, tool configs named in a constant list) for a line that mentions a removed path, and prints "`<file>` still mentions `<path>`". Never prints other contents, never edits, 1 MiB per file at most |
| G11 | **Evidence tiers** (MacOSCleaner) | each part carries a tier: **Certain** (exact id, receipt, launch item owned by program path, entitlement), **Likely** (container metadata, known-apps table, the strict-less receipt part), **By name** (G7). Certain is shown as today. Likely and By name are `kept` by default and drawn with their tier word; a bulk mark takes Certain only. This is the shape that D11 and E1's second part already have, made one rule |
| G12 | **Leftovers right after a removal** (MacOSCleaner, Pearcleaner's Sentinel without the daemon) | when a review that removed an app bundle finishes, the session starts one Leftovers lookup for that app's id (not a full rebuild) and the finish dialog says "N things of this app are still on disk, review them" with a key to open the page. The app's id has already left the index (F5) |
| G13 | **After-removal polish** (Mole, MacOSCleaner) | after removing a bundle: `lsregister -u <path>` as the user (drops it from Launch Services without a rebuild of the database); remove its tile from `com.apple.dock` `persistent-apps` through `defaults` only when the tile's `file-data` points at the removed path (then `killall Dock` runs **once, at the end of the whole review, and only if a tile was changed** (owner); it is **listed in the review among the commands that will run**, like any command, so it is seen before `y`; it is never run otherwise); a "restart needed" line when a daemon, kernel extension or system extension was part of it. Failures are one line each and never block |
| G14 | **Brew casks without `--zap`** (Mole runs `--zap`; we do not) | the cask's `zap` paths are in Homebrew's published data (see the catalog design, "Rule catalog"): for a Homebrew-managed app those paths are offered as ordinary rows, each with the usual checks, instead of running `brew uninstall --zap`, which would bypass the review. A cask that shares the bundle id with another install is plain `brew uninstall` (G2). Depends on the catalog; until then nothing changes |
| G15 | **Orphan-service protections** (Mole) | Leftovers' "program gone" rule for a launch item additionally never lists: items of MDM, endpoint-security, VPN or antivirus vendors (a constant list of id prefixes, shown dimmed with "remove with the vendor's own uninstaller"), `sh.brew.*` and `homebrew.mxcl.*` services, and an item whose program lies on a volume that is not mounted or inside an app bundle that Spotlight timed out on (when Spotlight does not answer, assume the app exists). A helper signed with a personal certificate and no parent app is never an orphan |
| G16 | **Container stubs** (Mole) | an empty container whose only entry is its metadata plist (a leftover with nothing in it) is offered as one row of size 0 and removed by moving the folder; no special op |
| G17 | **Helper collapsing and versions** (MacOSCleaner, Pearcleaner) | UI: helper `.app`s inside a bundle fold into their parent row; several installed copies of one app group under one header with each copy's version. Only a display change in `front/list.rs` and the bridge, no new evidence |

> **G14 was built in milestone 9** (`catalog/rules.rs`). The text below is why it waited.
>
> **G14 waits for milestone 9. Do not build it here.** Its zap paths come from the catalog
> (`data/catalog/casks.jsonl`, `catalog/rules.rs`), which does not exist until milestone 9, step 1
> and the reader. Until then a Homebrew-managed app keeps today's behaviour (plain
> `brew uninstall --cask`, then our own file-by-file review). When milestone 9's reader is
> built, **revisit G14 there**: it is listed in milestone 9's "Work that comes back to
> milestone 8". The plan for this milestone should show G14 as "deferred, blocked on
> milestone 9" and not as a task.

Already covered and not repeated: identity-bound confirmation (A1), `bootout`, the receipt reader
and the known-apps table. Not taken: G7's bundle-id-leaf guess ("the last label of the id may be a
folder name"), because it is a substring in disguise.

## Safety summary (the review of any change must check these)

1. A new path is offered only by an exact rule (id, exact name, receipt entry, known-app
   table entry with an anchored id, a bundle's own `CFBundleIdentifier`). No substring match
   anywhere.
2. Everything outside home is still protected by default and is unlocked only for the paths
   these rules found, through `Policy::allow_outside` (or `allow_temp` for the `C`/`T` entries,
   which never reach the elevator). Allowed roots for receipt paths are the list in E1;
   `/usr` (except receipt-listed paths under `/usr/local`, E4, kept by default and warned),
   `/System`, `/bin`, `/sbin`, `/Library/Apple` and every `com.apple.*` stay protected.
3. The elevated script is constant. Ops are a fixed set; data arrives only as `argv` and is
   quoted with `quoted form of`. Rust validates each op's arguments (shape, roots, `Policy`,
   resolved program) immediately before the call, and the identity guard runs inside the
   script, after the password.
4. A receipt is never judged orphaned from a receipt alone: the installed index is asked too.
5. A path listed by a live receipt or by an installed app is never a leftover.
6. A row from the known-apps table (Profile data) is never bulk-marked, carries a warning and
   makes the review need `y`.
7. `launchctl bootout` of a system daemon moves nothing by itself; if the daemon's process
   is still running afterwards the file is left and the failure shown.
8. The app still never asks for, reads or stores a password (`CLAUDE.md` rule unchanged).
9. Only **Certain** parts are bulk-marked (G11). Name variants, the receipt's second part, the
   `/usr/local` part and Profile data are `kept` by default.
10. A same-id sibling install narrows the plan to the bundle (G2). Vendor-protected and
    Homebrew services are never listed as orphans (G15).
11. Read-only checks (G10) never print or change a file's contents; the Dock edit (G13) touches a
    tile only when its path is the removed app's.

## Tests

- Unit and sandbox (`tempfile`), per work item: every row of the location table in B (found,
  not found, wrong date shape, name that only *contains* the exe); UUID container (match,
  other id, unreadable plist, plist with no key); known-apps table (anchored match,
  `com.evil.jetbrainsapp` refused, id shorter than 5, missing folder); receipt reader with
  fixtures (`--pkgs-plist`, `--pkg-info-plist`, `--files` for a bundle receipt, a receipt
  without a bundle, a receipt for an app installed elsewhere, a shared vendor folder).
- Script text: the constant-script test grows to cover each op, a hostile path (quotes,
  newline, leading `-`), and an identity key that differs (the script text contains the check;
  the `FakeRunner` records the argv order: `bootout` before `mv` for the same item).
- `Elevator` fake: identity change reported as "changed", item left, review result wording.
- Holding: a manifest without the new fields still loads and restores as before; a new entry
  records `uid`, `gid`, `mode`, `elevated`; restore of an elevated item with an unwritable parent
  asks the elevator (`put`), a cancelled prompt shows the manual commands.
- `/usr/local` parts: found only when the receipt lists them, never Homebrew's, `kept` by default,
  skipped by bulk marks, shown with the warning.
- Review: a Profile data row makes `Consent::DefaultKey` refused (`Session::confirm` and
  `to_irreversible`), in a test beside the existing ones for commands.
- G items: each has a sandbox test with a case that must be found and one that must not:
  sibling guard (two bundles, one id), entitlement list (a name in and a name not in it),
  native-messaging manifest (path inside, path outside, symlink, over 64 KiB), launch item by
  program path (inside, outside), name variants (`Foo Bar` -> `FooBar`, `Foo-Bar`; refuses
  `Library`, 4 characters, a substring), channel words (`<id>.stable` found, `<id>.stablex`
  not), tiers (bulk mark takes Certain only), vendor-protected services (listed dimmed),
  receipt strict part (a path that starts the id at a boundary found; `<id>x` not), config hint
  (a mention found, contents never in the output).
- Session: a receipt group in both pages, marked in one and shown marked in the other
  (the mark belongs to the path); `r` re-reads the app index (F5).
- `session_is_ui_free` stays green; no front-end code decides what may be removed.
- **Manual, real prompt, on a throwaway app and a throwaway launch daemon the tester
  installs** (F7): accept; cancel; no GUI session; item swapped for a symlink after the review
  (identity guard); daemon `bootout` then move; restore of a daemon (owner `root:wheel`, loads
  again); `port uninstall` of a small port; receipt moved out and back (`pkgutil --pkgs`
  agrees both times). Written down in `docs/development.md`.

## Documents to update when this is built

`CLAUDE.md` (the "Never ask for a password" paragraph and the `elevate.rs` description: the new
ops and the identity key; the code map: `catalog/receipts.rs`, `catalog/knownapps.rs`),
`README.md` and `docs/features.md` (what the pages find), `docs/safety.md` (the new rules),
`docs/known-limits.md` (remove F1-F3, F5, F6, F8; add what remains), `CHANGELOG.md`
(under **Unreleased**, in the same commit as each change), and the milestone 6 design (a pointer
to this one and a corrected "bootout" line).

## Order of work

Small and independent first, the privileged change before the new evidence that depends on it:

1. **A1** identity guard (small, closes a real gap, no new op).
2. **A2 to A4** record format, `bootout`, `port` through the prompt, owner on restore
   (the manual list above is mandatory for this step).
3. **B** locations, **C** UUID containers, **F4 to F6** (all exact-id lookups, no privileged
   code).
4. **D** known-apps table.
5. **E** receipts, last of the first group because it adds a reader, a new owner kind and the
   receipt-move through the prompt. E1 is the strict rule of D14 from the start.
6. **G** in this order, each small: G6, G5, G4, G8 (exact, no new reader), G2, G9 (guards and
   labels), G1 (uses E's reader), G3, G11 (tiers, touches the list rows), G7, G15, G16, G10,
   G12, G13, G17. **G14 is not built in this milestone: it waits for the rule catalog of
   milestone 9** (see the note below).

Each step is its own commit with its tests, docs and changelog line.

## Questions answered (2026-12-21)

- **Q1** `port uninstall` in the same batch: **yes** (D9, A3).
- **Q2** stale receipt with nothing else left: **list it** (D10, E2).
- **Q3** `/usr/local` paths from receipts: **yes, listed separately with a warning, default
  kept** (D11, E4).
- **Q4** owner and mode in the manifest: **not stored; add them** (D12, A4). The restore of a
  root-owned item fails today, which the manual test list must confirm.
- **Q5** Profile data needs `y`: **yes** (D13, D).
- **Second round (owner, 2026-12-21):** take the uninstall and leftovers evidence list except
  the badges and the Trash watcher; take the catalog, the other cleanup targets, duplicates and
  the app updater (their own design). Not wanted: maintenance, startup items, privacy and
  malware tools, large and old files, storage history, per-app space, slimming, package views,
  the journal and JSON output.

## Answered (second batch, 2026-12-21)

- **A4, restored tree:** the recorded top-level `uid:gid` is applied to everything inside (default).
- **Elevated restore dialog:** reuses the review's "asks for your password" text, plus one line
  saying it is a restore.
- **G3:** in process with `security-framework`; fall back to `CommandRunner` + `codesign` only if
  it does not work well.
- **G7:** name-variant matches are **Uninstall only**; Leftovers keeps exact ids and exact names.
- **G13:** `killall Dock` once at the end, only if the Dock was changed, shown in the review's
  command list.
- **E1 allowed roots:** the list stays as written; widen only with a measured case.

## Still open

Nothing from this document. The build plan may raise new questions.
