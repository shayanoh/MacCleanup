# Rule catalog, more cleanup targets, duplicates and an app updater (milestone 9)

Status: **built 2026-12-22** (plan: `../plans/2026-12-22-catalog-targets-duplicates-updates.md`;
deferred items are in section "Order of work", step 5). The owner picked these from a read of six
other tools (CleanMyMac and AppCleaner from their web pages only; Kudu, Mole, Pearcleaner and
MacOSCleaner from their source). The uninstall and leftovers evidence from the same read is in
`2026-12-21-uninstall-leftovers-evidence-design.md` (called "the evidence design" below, work
item G).

## What the owner chose

| # | Decision |
|---|---|
| H1 | Use a **data-driven rule catalog** for what an app leaves behind, and **document how to refetch it and how to check whether upstream changed** (section 1). |
| H2 | Add the **cleanup targets** of section 2 (all of Mole's and MacOSCleaner's list except Mail attachments). |
| H3 | Add a **duplicate finder** (section 3). |
| H4 | Add an **app updater** (section 4). |
| H7 | **Answered 2026-12-21 (round 2):** only the **boot volume** is in scope, so T13 is out; the updater fetches with an **HTTP crate**, not `curl`; duplicates use **5 MiB** and keep the **oldest** copy, both as named constants (section 3). |
| H6 | **Answered 2026-12-21:** catalog rows are never bulk-marked (Q1); the updater is a **tab of the Uninstall page** (Q2); T11 is **dropped** (Q3). |
| H5 | Not wanted: maintenance tasks, startup items, privacy and malware tools, large and old files, storage history, per-app space, slimming, package views, a journal, JSON output. |

## Licences (read first)

Our repository is MIT.

| Source | Licence | What we may do |
|---|---|---|
| Homebrew cask data (`formulae.brew.sh/api/cask.json`, from `Homebrew/homebrew-cask`) | BSD-2-Clause (the repository's `LICENSE`; the API file is generated from it, not checked separately) | use the data, keep the copyright notice in `THIRD_PARTY_NOTICES.md` and in the release files |
| Kudu `rules/darwin/*.json` | MIT | same, with its notice |
| Mole | GPLv3 | **ideas only**, no code and no data |
| MacOSCleaner | GPLv3 + Commons Clause + non-commercial | **ideas only**. Its 2,422-path catalog is not public anyway (see 1.1) |
| Pearcleaner | Apache-2.0 + Commons Clause | ideas only |

## 1. The rule catalog (H1)

### 1.1 What exists, measured 2026-12-21

| Source | What it holds | Size and shape | Verdict |
|---|---|---|---|
| **Homebrew cask API** | per cask: `token`, app names, `uninstall` stanza (`quit` bundle id, `launchctl` labels, `pkgutil` ids, `login_item`), `zap` stanza (exact paths, `~` and globs) | 7,965 casks, 20 MB JSON; 5,003 have `zap` paths; 24,887 zap paths (24,334 under `~`, 399 under `/Library`, 146 elsewhere, 2,928 with a glob); 1,508 casks name a `quit` id, 677 a `pkgutil` id, 524 a launch label. A projection of just those fields is 1.8 MB (266 KB gzipped) | **the source.** Public, curated by many maintainers, has exact ids. Served with `ETag` and `Last-Modified`, so "did it change" is one request |
| **Kudu** `rules/darwin/*.json` | cache-cleaning rules: apps (95 entries, 197 paths), browsers 20, databases 21, gaming 7, GPU cache 2, system 27, Steam 1 | about 250 entries, small JSON with a schema and a `find-cache` helper | **optional second source** for the Caches & Projects page (cache folders of apps), not for uninstall. Medium value |
| MacOSCleaner | "2,422 known remnant paths for 305 apps" | the tracked repository holds only a 46 KB test fixture (`known_residual_catalog_snapshot.json`); the real catalog is a private asset and the project says tracked scripts must not carry vendor paths | **not a source** (cannot be fetched, and its licence forbids it) |
| Mole `appfiles.json` | Mole's own install manifest (1.2 KB: its config and cache paths) | not a catalog of other apps | not a source |
| Pearcleaner | no data catalog found in a read of its source (not searched exhaustively) | | not a source |

So the answer to "use A21" is: **use Homebrew's cask data as the catalog, Kudu's rules as an
optional addition for caches, and take only the *idea* from the other three.**

### 1.2 How the catalog is used (evidence rules)

A catalog entry is third-party knowledge, so it is **evidence of the middle strength** (tier
"Likely", evidence design G11): it is never bulk-marked, it is shown with its source
("listed by Homebrew cask `google-chrome`"), and every path still goes through `Policy`.

- **Matching a cask to an app (Uninstall).** The cask's `quit` bundle id equals the app's id
  (or one of its nested helper ids), **or** the cask's `pkgutil` id equals the id of a receipt
  that lists the app's bundle (evidence design E). A cask with neither is used only when
  `<brew prefix>/Caskroom/<token>` exists, because then the link is real. **Never matched by
  name alone.** A cask that matches two installed bundles is dropped (evidence design G2).
- **What a match adds.** The cask's `zap` paths that exist: `trash` and `delete` entries.
  `rmdir` entries are **not** offered (they are shared vendor folders such as
  `~/Library/Application Support/Google`). `launchctl` labels become the `bootout` list of
  evidence design A2 (user agents as the user, `/Library/LaunchDaemons` in the batch).
- **Path rules.** `~` is the user's home. A glob is allowed in the last component only and
  must stay inside its parent. A path with `..`, a relative path, or one outside these roots
  is dropped: `~/Library/...`, `~/.config/<x>`, `~/.cache/<x>`, `~/.local/share/<x>`,
  `~/.<x>` (a dot-folder of 5 characters or more directly in home), `/Library/{Application
  Support, Caches, Preferences, LaunchAgents, LaunchDaemons, PrivilegedHelperTools,
  PreferencePanes, Logs}`. `/Users/Shared` and `/var/db/receipts` entries are skipped (receipts
  have their own code, evidence design E). Then `Policy::classify` and the usual checks decide,
  and `Policy::allow_outside` unlocks only what the rule found.
- **Leftovers.** A cask whose ids match **no** installed app (not in the index, not by receipt)
  and whose zap paths exist becomes a leftover group: "Homebrew's data lists these as `<Name>`'s;
  `<Name>` is not installed". It is subject to the same checks as every leftover (not Apple's,
  not protected, idle 30 days, nothing running from it). A path that any *installed* app's cask
  also lists is skipped as shared.
- **Profile data.** A zap path that lies in a browser, mail or password-manager data folder
  carries the `warn` line and the `y`-only confirmation of evidence design D13 (the same flag
  as the known-apps table, which this catalog also supersedes where they overlap).
- **Brew without `--zap`** (evidence design G14): for a Homebrew-managed app the zap paths are
  ordinary rows in our review instead of `brew uninstall --zap`.

### 1.3 Shipping it: a snapshot in the repository, never a live download

The app makes **no network call of its own today** (its only outside reach is through tools it
runs, such as `curl` to the Docker socket). The catalog stays that way: it is a **snapshot
committed to the repository**, compiled into the binary, refreshed by the maintainers.

```
data/catalog/SOURCES.json       what was fetched, from where, when, with which validators
data/catalog/casks.jsonl        projection of the cask API, one cask per line, sorted by token
data/catalog/kudu-darwin.jsonl  optional: Kudu's darwin rules, one rule per line
THIRD_PARTY_NOTICES.md          BSD-2-Clause and MIT notices (also packed in release files)
scripts/sync-catalog.py         refetch and check (run with python3 -I)
```

`casks.jsonl` keeps only what the rules above read: `t` (token), `a` (app file names), `q` (quit
ids), `p` (pkgutil ids), `l` (launchctl labels), `z` (zap trash and delete paths) and nothing
else. **One line per cask, sorted, uncompressed**, so a refresh is a small, reviewable git diff
and git packs it well (no `flate2` needed; the binary grows by about 1.8 MB, to be measured).
`SOURCES.json` records, per source: the URL, `fetched_at`, `etag`, `last_modified`, the SHA-256
of the raw download, the cask count and the upstream revision (`tap_git_head` for casks, the
commit for Kudu).

**Refetching: `scripts/sync-catalog.py`.**

```bash
python3 -I scripts/sync-catalog.py --check    # asks upstream if anything changed; changes nothing
python3 -I scripts/sync-catalog.py --write    # fetches, projects, rewrites data/catalog/*, prints a summary
```

- `--check` sends one request to the cask API with `If-None-Match: <etag>` (and
  `If-Modified-Since`). 304 means up to date (exit 0). Anything else it downloads to a temporary
  folder, projects, and prints what would change: casks added, removed, with changed ids, with
  zap paths added or removed. Exit 1 when something differs. For Kudu it compares
  `git ls-remote <repo> HEAD` with the stored commit.
- `--write` does the same and then replaces the files, in one step, only when the projection
  parses and passes the path rules (a refused path is counted and listed, not shipped).
- The summary is the review: a maintainer reads "new zap paths in home dot-folders" and "paths
  refused" before committing. The Rust rules decide what is ever offered, so a changed catalog
  cannot widen what the app may touch beyond the roots in 1.2.
- **When.** Before every release (a step in `docs/development.md`, "Releasing", run `--check`),
  and optionally a scheduled workflow that runs `--check` weekly and only reads (it keeps the
  read-only token of the CI workflow; a red run is the reminder). A workflow that opens a pull
  request or an issue needs write permission and is left out unless the owner wants it.
- **A test reads the shipped file**: every path in it passes the shape rules, none is protected,
  none contains `..`, and the count of casks is not zero. A broken refresh fails CI.
- The app does not check for catalog updates at run time. Users get a newer catalog with a
  newer release. (A run-time refresh would be the first network call and is not part of this.)

### 1.4 Open questions

- ~~Bulk-marking catalog rows~~: **no**, decided by the owner. They are markable one by one,
  `kept` by default, and the review needs `y` when any is marked.
- ~~Kudu's rules~~: **in the first version** (owner).
- How big a binary growth is acceptable? The projection is 1.8 MB raw; pruning to casks that have
  a `quit` or `pkgutil` id or a launch label, and dropping `z` for the rest, would cut it, but
  the pruned size is not measured yet.

## 2. More cleanup targets (H2)

Where a thing is a folder or a file it joins an existing list through `catalog/` and the usual
rules (review, soft delete, `Policy`, a mark belongs to the path, no elevation: these are in the
user's home). Where a program has its own command, the command is used. Paths are from Mole's
and MacOSCleaner's sources; **"here" is what exists on this Mac today**. Every target needs a
`tempfile` test with a fixture, and a real-Mac check.

| # | Target | Rule | Here | Notes |
|---|---|---|---|---|
| T1 | **Old browser versions** | `<App>.app/Contents/Frameworks/<X> Framework.framework/Versions/<ver>` for Chrome, Edge, Brave (and Chromium forks by the same layout): every version folder that is **not** `Current` and not the target of the `Current` symlink; app not running; the folder is writable by the user (no elevation); one row per version | **yes**: Chrome 159.0.8154.59 and .110 (both 767 MB by `du`), Edge 110.0.1587.50 and .57 (433 MB each) | the biggest find on this Mac. `du` counts both, but files may be clones or hard links, so the row's Frees comes from our clone-aware Space, not `du`. **Unverified:** whether removing an old version changes `codesign --verify --deep --strict` on the app; test it on a throwaway copy first. Browser updaters keep the old version so a running window survives an update |
| T2 | **Xcode DeviceSupport** | `~/Library/Developer/Xcode/{iOS,macOS,watchOS,tvOS,visionOS,xrOS} DeviceSupport/<device version (build)>`: keep the newest **2** per platform by version, offer the rest; skipped while Xcode or a build is running | `iOS DeviceSupport` exists, 8 KiB | symbols are rebuilt the next time a device with that version connects (Mole's comment: 1 to 3 GB each). The "keep 2" is shown on the row |
| T3 | **Xcode documentation cache** | `/Library/Developer/Xcode/DocumentationCache` | absent | root-owned: **listed only when the user can write it**, which is probably never; no elevation for caches (the temp-files rule). Likely dropped when T2 ships |
| T4 | **Forgotten installers** | files whose extension is `.dmg .pkg .mpkg .iso .xip`, and `.zip` only when `unzip -Z1` (one call, timeout) shows a top-level `*.app` or `*.pkg`; in `~/Downloads` (top level and one folder down), `~/Library/Mobile Documents/com~apple~CloudDocs/Downloads` and `~/Library/Containers/com.apple.mail/Data/Library/Mail Downloads` (installers only, never other attachments); `kept` when modified in the last **7 days** or held open (`lsof`, which also covers a mounted `.dmg`) | 3 candidates in `~/Downloads` at depth 2; iCloud Downloads 8 KiB; Mail Downloads 332 KiB | new section "Installers" on the Caches page. **iCloud Downloads is `kept` and warned**: moving a file out removes it from iCloud Drive on every device. Homebrew's download cache is already a tool entry (`Library/Caches/Homebrew`), and Telegram's cache is already listed as offline media (`safety.rs`, `tools.rs`), so neither is scanned again |
| T5 | **Local AI models** | **Hugging Face** `~/.cache/huggingface/hub/{models,datasets,spaces}--*` one row per repository folder; **LM Studio** `~/.lmstudio/models/<publisher>/<model>` one row per model, not while LM Studio runs; **Whisper** `~/.cache/whisper/*.pt` one row per file; **MLX** models live in the Hugging Face cache; **Ollama** is a **command row** `ollama rm <name>` (id `ollama:<name>`, name only after `safe_name`, program pinned, sizes from `ollama list`), never a folder move: its blobs are shared by manifests and a moved blob corrupts other models | Hugging Face 4 KiB; Ollama, LM Studio, Whisper absent | the whole folders are already known to `safety.rs` as "offline downloads" caches; this adds the per-model rows and the Ollama command. On the **Runtimes** page, section "Local AI models" (things re-downloadable by a command or a name) |
| T6 | **Old CLI agent versions** | `~/.local/share/claude/versions/<v>`, `~/.local/share/cursor-agent/versions/<v>`, `~/.copilot/pkg/universal/<v>`: the version the active symlink (`~/.local/bin/claude`) points to is never offered, nor the newest **1** other; the rest are rows | Claude Code: 2.1.351, 2.1.352, 2.1.353 (link points to 353) | Mole keeps 1 previous by default. Skipped while that agent runs |
| T7 | **iOS and iPadOS device backups** | `~/Library/Application Support/MobileSync/Backup/<UDID>`: one row per backup, labelled from its `Info.plist` (`Device Name`, `Last Backup Date`, `Product Version`) | folder exists, empty | **the only copy of a phone's data** may be here. Mole only reports it and never deletes. Ours: `kept`, `warn` ("may be the only backup of this device"), Profile-data treatment (`y` only), never bulk-marked |
| T8 | **Cached device firmware** | `*.ipsw` in `~/Library/iTunes/{iPhone,iPad,iPod} Software Updates`, `Apple TV Software Updates` and in `~/Library/Group Containers/*.group.com.apple.configurator` | absent | re-downloadable; a file held open is locked |
| T9 | **UTM and Tart** | UTM: `~/Library/Caches/com.utmapp.UTM/*`, its container `Data/Library/Caches/*` and `Data/tmp/*`, not while UTM runs. Tart: `~/.tart/cache` only (OCI image cache), never `~/.tart/vms` (those are the user's machines), and only when `tart` is not running | absent | |
| T10 | **Handoff clipboard cache** | contents of `~/Library/Group Containers/group.com.apple.coreservices.useractivityd/shared-pasteboard` | 308 KiB | Apple's folder, so `kept` like Apple-named temp entries (markable one by one). It can hold what was copied (a privacy gain) |
| T11 | ~~Notification Center database~~ | **dropped by the owner**: a live SQLite database that the service holds open; pruning it is maintenance, which is not wanted | 6.7 MB | not built |
| T12 | **Failed Time Machine backups** | `*.inProgress` folders under `/Volumes/<destination>/Backups.backupdb/<machine>/` (older backup layout), destination from `tmutil destinationinfo`, only when mounted | destination "Lenovo PS8S Time Machine" is configured but **not mounted** | removing one needs root and `tmutil delete`, which is a new pinned program in the elevated step (evidence design A2's `run`). Not designed here: a section on the Time Machine page, after the batch of A2 to A4 is proven. Deferred |
| T13 | ~~`.DS_Store` on external and network volumes~~ | **out of scope (owner): only the boot volume is handled.** Other volumes, and the cross-volume soft-delete problem (`softdelete.rs` maps `EXDEV` to an error), are not worked on | | not built |
| T14 | **Docker build cache** (Kudu) | | | already built (milestone 3) |

Mail attachments (CleanMyMac) are not taken, by the owner's choice.

### Placement

T1, T4, T8, T9, T10 are folder or file rows on the **Caches & Projects** page (T4 gets its own
tab through `CACHES_TABS`). T2, T6 are rows on the **Runtimes** page next to the toolchains
they belong to (version-shaped data). T5 is a **Runtimes** section. T7 is Caches with the
Profile-data flag. No new page, so no digit shift in `docs/keys.md`.

### Rules these share with milestone 7 (temp files)

Owned by the user, in a folder the user can write, not a symlink, not a socket, not a running
program's file (`OpenFiles`), a recent file is `kept`, nothing elevated. The delete job asks
again before moving (`DeleteJob::start_guarded`). A list of what is offered is built on a
thread and read once per session (`r` reads again).

## 3. Duplicate finder (H3)

**What the others do.** MacOSCleaner groups by size, then a 4 KB header hash, then a full
SHA-256, skips system folders, `Library`, version-control folders, caches, package managers,
asset catalogs, app bundles and source or database extensions, and keeps the oldest or newest by
default. CleanMyMac limits itself to Downloads, Documents and Desktop-like folders.

**Ours, with what only we know.**

- **Where.** The folder the Explorer shows, or the folder given on the command line. Not the
  whole home folder by default and never `Library`. A folder is chosen with a key on the
  Explorer ("find duplicates here"), so the walk is small and the user knows what it covers.
- **Which files.** Regular files of **5 MiB or more** (`MIN_DUPLICATE_BYTES`; below that the count explodes and the
  gain is nothing), not inside an app bundle, a `.git`, `node_modules`, a photo library or
  another package (`LSTypeIsPackage`-style folder), not protected by `Policy`.
- **Stages.** Group by exact size; within a group, hash the first 64 KiB; within what still
  matches, hash the whole file (SHA-256, or BLAKE3 if its docs and speed justify it: check
  both crates' current docs with Context7 before `cargo add`). Reads run on `bg::walk_pool()`,
  through `bg::Latest`, with `bg::Work` progress and a cancel switch, never on the UI thread.
- **Space is clone-aware.** Two files already sharing blocks (an APFS clone, which `scan.rs`
  detects with `clone_facts`) or hard-linked to the same inode **free nothing when one of them
  is deleted**. They are shown in the group as "already shares disk space" and cannot be marked
  as a saving; the group's "frees" figure counts only the copies that own their blocks
  (`Scanner::space_of_set`). No other tool says this, and it is the number that matters.
- **A group always keeps one.** The session refuses a mark that would leave a group with
  nothing, whatever key or click made it (a rule in `session/marks.rs`, with a test). The
  kept copy is the **oldest** by default (`KEEP_DEFAULT`), and the user can change which.
- **Tunables in one place.** The module starts with a block the owner can edit later:

  ```rust
  // Tunables for the duplicate finder. Change them here only.
  /// Files smaller than this are never looked at: below it the groups are many and the gain small.
  pub const MIN_DUPLICATE_BYTES: u64 = 5 * 1024 * 1024;
  /// Which copy of a group stays unmarked when the group is first shown.
  pub const KEEP_DEFAULT: Keep = Keep::Oldest; // Oldest | Newest
  /// Bytes hashed in the cheap second stage before a full hash.
  pub const HEADER_HASH_BYTES: usize = 64 * 1024;
  ```

  The tests use these constants, not literal numbers.
- **Where it shows.** A new page "Duplicates" in the sidebar, built like the Explorer's list
  (same columns, sort cycle, graph keys and filter), rows are groups with the copies beneath.
  A new sidebar entry **shifts the menu digits**: `front/keys.rs` `PAGES` and the
  `docs/keys.md` key table change together (the existing rule).
- **Safety.** Nothing is deleted except through the review and soft delete. Content hashing is
  the only evidence used: two files with the same hash are the same bytes. Names, dates and
  similarity are never evidence ("similar photos" is not part of this).

Open: the BLAKE3 or SHA-256 choice, whether the page can also be opened on the
folder of the row selected on Home (the draft says yes), and the cost on a spinning or network
volume (the walk shows its progress and can be cancelled; it never starts by itself).

## 4. App updater (H4)

**What the others do.** Pearcleaner checks three sources: Sparkle apps (it embeds the Sparkle
framework and runs `SPUUpdater` against each app's `SUFeedURL`, with a DevMate fallback), the
App Store (the public iTunes lookup API by bundle id or `adamID`, entity `desktopSoftware` for
Mac apps and `macSoftware` for iPad apps, several regions as a fallback) and Homebrew casks,
and it can adopt a manually installed app into Homebrew. It installs App Store updates through
private Apple frameworks (`CommerceKit`, `StoreFoundation`). CleanMyMac has the same three
lists.

**Ours: check and point, never install by private APIs.**

On this Mac: 142 apps, 18 with a Sparkle feed, 20 from the App Store, 4 Homebrew casks (checked
2026-12-21; the iTunes lookup answered without an account).

| Source | How we find the installed version and the newest | What the page can do |
|---|---|---|
| **Homebrew casks** | `brew outdated --cask --greedy --json=v2` through `CommandRunner` (no network call of ours: brew's own) | an "Update" action that is a **command row**, `brew upgrade --cask <token>`, run through the existing review and `CommandJob` (cancelable, own process group, `y` to confirm) |
| **Mac App Store** | apps with `Contents/_MASReceipt`; `GET https://itunes.apple.com/lookup?bundleId=<id>&entity=desktopSoftware&country=<region>` (the app's own store region, then a short fallback list); compare `version` with `CFBundleShortVersionString` | "Open in App Store" (`macappstore://apps.apple.com/app/id<adamID>`). We do **not** install: that needs private frameworks |
| **Sparkle** | `SUFeedURL` from `Info.plist` (HTTPS only; a plain-HTTP feed is shown as "not checked"); fetch the appcast; the newest `<item>` with `sparkle:version` greater than `CFBundleVersion`, `sparkle:minimumSystemVersion` at most this macOS, no `sparkle:channel` (so no beta channel) and not a delta-only item | "Open the app" (it updates itself) and the release-notes link. Approximate by design; the row says "update likely" |

- **It is the first network use of the app.** So: it never runs by itself; the page has an
  explicit key ("check for updates") and says what it sends before the first run: bundle ids
  of installed App Store apps go to Apple's public lookup, Sparkle feed requests go to each
  app's own vendor. No account, no identifier of the user or the Mac, no cookies. The
  User-Agent is a generic `maccleanup`. A global "no network" switch (`--offline`) turns the
  page off. `docs/safety.md` and `README.md` say all this.
- **Where.** A page "Updates" in the sidebar (another menu-digit shift, see section 3), or a
  tab of the Uninstall page, which already has the installed index and each app's id, version
  and owner (`macports`, `brew`, `pkg:<id>`). **Decided: a tab of the Uninstall page**
  (no new digit, the data is the same), titled "Updates".
- **Crates (owner: an HTTP crate, no child process per fetch).** An HTTP client and an XML
  reader are new dependencies, added with `cargo add` after their current docs are read through
  Context7 (candidates, not decisions: `ureq` for a small blocking client, `quick-xml` for
  appcasts; check the TLS backend, the binary size and the `cargo install` build time on
  Rust 1.95). Fetches run on the background pool, one at a time per host, with a timeout and a
  size cap on the body, never on the UI thread. Tests cannot use `FakeRunner` for this, so a
  small `Fetcher` trait (get a URL, return status and bytes) has a real implementation over the
  crate and a fake that answers from `tests/fixtures/updates/`, as `CommandRunner` does for
  commands. The `User-Agent` stays the generic `maccleanup`.
- **Limits (say them in the page).** Sparkle feeds have channels, phased rollouts, critical
  flags and minimum versions that only Sparkle fully understands: the page can show "an update
  may exist" for a feed whose newest item is not for this user. A feed behind login or on a
  dead host is "not checked". An iPad-only App Store app that runs on the Mac is found with
  the `macSoftware` entity.
- **Not taken from Pearcleaner:** installing App Store updates through private frameworks,
  embedding Sparkle, adopting apps into Homebrew, and the iOS app installer.

Open: the Sparkle approximation is acceptable only if the wording is honest; the owner decides
whether "likely" rows without the download link are worth showing at all.

## Work that comes back to milestone 8

**G14 (evidence design): brew casks without `--zap`. Revisit it as soon as the catalog reader
exists** (order of work, step 1, second half). It was left out of milestone 8 on purpose because
its data is this catalog's. What to do then:

- For an app owned by Homebrew (`owner` is `brew`), build the Uninstall group from the cask's
  `zap` paths (section 1.2) as ordinary rows, instead of letting `brew uninstall --zap` delete
  them unseen. The uninstall command stays plain `brew uninstall --cask <token>` and runs after
  the folder moves, as it does today.
- A cask that shares the bundle id with another install is plain `brew uninstall` and gets no
  zap rows (the same-id sibling guard, evidence design G2).
- Tests: a brew-owned app gets the zap rows; the command carries no `--zap`; a shared-id pair
  gets none.
- Docs: remove the "waits for milestone 9" note in the evidence design and its "deferred"
  line in the plan; add the behaviour to `docs/features.md`.

The milestone 8 plan lists G14 as blocked on this; the milestone 9 plan must list it as a task
right after the reader.

## Safety summary

1. The catalog never widens reach: the Rust path rules, `Policy` and the usual checks decide,
   the data only names candidates. The shipped file is tested against those rules.
2. Third-party data is Likely, never Certain: not bulk-marked, `kept`, with its source named.
3. Nothing here is elevated. Targets that need root (T3, T12) are deferred or dropped.
4. The duplicate finder's only evidence is identical content; it never leaves a group empty,
   and it counts clone-shared copies as saving nothing.
5. The updater runs only when asked, sends only public lookups, installs nothing itself except a
   `brew upgrade` that goes through the review.
6. Licences: Mole, MacOSCleaner and Pearcleaner are ideas only.

## Tests

- Catalog: the projector (`scripts/sync-catalog.py`) has a test with a tiny fixture cask API;
  `--check` with a 304 fixture; the shipped file passes the path rules; a cask matched by `quit`
  id, by `pkgutil` id, by Caskroom, and not by name; a zap path with `..`, relative, outside the
  roots or with a glob in the middle is dropped; two casks sharing a path are "shared".
- Targets: each row of the table has a sandbox test with a found and a not-found case (old
  browser versions never offer `Current` or the link target; DeviceSupport keeps 2; an
  installer inside a mounted image is locked; a `.zip` without an app is not offered; Ollama
  names go through `safe_name`; a backup folder is `kept` and needs `y`).
- Duplicates: equal size different content (not a group), equal content (a group), a clone pair
  (`cp -c`, APFS only) saves nothing, a hard link saves nothing, a group cannot be emptied,
  the size threshold (`MIN_DUPLICATE_BYTES`), protected and package folders skipped.
- Updater: feeds and lookups come from fixtures through a fake `Fetcher`; HTTP-only feed "not
  checked"; a beta-channel item ignored; an offline switch makes no call.
- `session_is_ui_free` stays green.

## Documents to update when this is built

`CLAUDE.md` (code map: `catalog/rules.rs`, the duplicate and updater modules, `data/catalog`),
`README.md` and `docs/features.md`, `docs/safety.md` (the network paragraph, the catalog rules),
`docs/keys.md` (any menu digit that moves), `docs/known-limits.md`, `docs/development.md`
("Releasing": the catalog check), `THIRD_PARTY_NOTICES.md` (new), `CHANGELOG.md` (under
**Unreleased**, same commit as each change).

## Order of work

1. **Catalog snapshot and `scripts/sync-catalog.py`** (no app code; the first `--write`, the
   notices, the release-checklist step), then the reader and its matching rules in `catalog/`,
   then **G14 of milestone 8** (see "Work that comes back to milestone 8" above).
2. **Targets** that need no new idea: T1, T6, T2, T4, T5 (Ollama command last), T8, T9, T10, T7.
3. **Duplicates** (new page, the digit shift).
4. **Updater** (the network paragraph and the first run text first).
5. Deferred, decided later: T3, T12. (T11 is dropped, T13 is out of scope.)

Each step is its own commit with its tests, docs and changelog line.

## Open questions

- **Q1.** ~~Catalog rows bulk-marked?~~ **No** (owner). Markable one by one, `kept`, `y` to confirm.
- **Q2.** ~~T13~~ **out of scope** (owner): boot volume only.
- **Q3.** ~~T11~~ **dropped** (owner).
- **Q4.** ~~Updater placement~~ **a tab of the Uninstall page** (owner), no new menu digit.
- **Q5.** ~~Updater transport~~ **an HTTP crate** (owner), no child process per fetch.
- **Q6.** ~~Duplicates~~ **5 MiB minimum, oldest copy kept** (owner), as named constants.
- **Q7.** ~~Kudu's rules~~ **in the first catalog version** (owner). `kudu-darwin.jsonl` ships with the first snapshot, apps, browsers, system, gaming and GPU files only (no databases, no `cleanupAction` entries).
