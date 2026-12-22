# Rule catalog, cleanup targets, duplicates, updater (milestone 9) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task (the owner chose inline execution). Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Name more of what an app leaves behind from Homebrew's and Kudu's public data, offer more cleanup targets, find duplicate files and tell the user which apps have updates.

**Architecture:** The catalog is a snapshot committed to `data/catalog/` and compiled in; `catalog/rules.rs` turns it into candidate paths that pass the same `Policy`, review and soft delete as everything else. New targets are rows of the existing list; duplicates are a new UI-free module plus one page; updates are a new UI-free module plus one tab of Uninstall.

**Tech Stack:** Rust 2024 (`rust-version` 1.100), nsh, `blake3` (duplicates), `ureq` and `quick-xml` (updater), Python 3 standard library for the sync script.

**Spec:** `docs/superpowers/specs/2026-12-21-cleanup-targets-catalog-design.md`

## Global Constraints

- Catalog rows are tier **Likely**: never bulk-marked, shown with their source, review needs `y` (set `AppPart.warn`).
- A cask is **never matched by name alone**. `rmdir` entries are never offered. A glob is allowed in the last component only.
- Allowed roots: `~/Library/…`, `~/.config/<x>`, `~/.cache/<x>`, `~/.local/share/<x>`, `~/.<x>` (5 characters or more), `/Library/{Application Support, Caches, Preferences, LaunchAgents, LaunchDaemons, PrivilegedHelperTools, PreferencePanes, Logs}`.
- No network call except the updater, and only on the user's key. `User-Agent` is `maccleanup`. No cookies, no identifiers.
- No elevation for any new target. Nothing is deleted except through the review and soft delete.
- Dependencies only with `cargo add`, after reading current docs through Context7.
- `session/` and the new `catalog/`, `dups/`, `updates/` modules use no `nsh_*` and no `crate::front`; front ends decide nothing about marking or deleting.
- Tests run only in `tempfile` sandboxes; programs only through `FakeRunner` / a fake `Fetcher`.
- Each task: `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, its docs line and `CHANGELOG.md` **Unreleased** line, one commit.
- After each phase: a code review of the phase's diff; real findings fixed as their own commits, before the next phase.

## Review Focus

- A catalog path that is a symlink out of its root (`~/Library/Caches/x -> ~/Documents`): the link may be moved, its target never followed. (Task 2)
- A catalog glob that would match a whole shared folder (`~/Library/Caches/*`): dropped, a glob needs a literal prefix of 5 characters or more. (Task 1 and 2)
- `cargo install` without `data/catalog` in `Cargo.toml`'s `include`: the build must not break. (Task 1, `scripts/check-crate.sh`)
- Duplicates: marking a folder that holds every copy of a group: the review refuses. (Task 17)
- Updater: a huge, hostile or non-UTF-8 appcast: capped, "not checked", never a panic. (Task 22)

---

## Phase 1: the catalog, then G14

### Task 1: Sync script and first snapshot

**Files:**
- Create: `scripts/sync-catalog.py`, `scripts/test_sync_catalog.py`, `data/catalog/{SOURCES.json,casks.jsonl,kudu-darwin.jsonl}`, `THIRD_PARTY_NOTICES.md`
- Modify: `Cargo.toml` (`include` gains `/data/catalog` and `/THIRD_PARTY_NOTICES.md`; hand edit, no cargo command sets `include`), `scripts/package.sh` (pack the notices), `.github/workflows/ci.yml` (run the script's test), `docs/development.md` ("Releasing": `--check`)

**Interfaces — Produces:**
- `casks.jsonl`: one object per line, sorted by token: `{"t":token,"a":[app file names],"q":[quit ids],"p":[pkgutil ids],"l":[launchctl labels],"z":[zap trash and delete paths]}`; empty keys omitted; a cask with no `z` omitted.
- `kudu-darwin.jsonl`: `{"id":…, "n":name, "p":[path templates]}`; templates use `~/` and at most one `*` component inside the path.
- `SOURCES.json`: per source `url, fetched_at, etag, last_modified, sha256, count, revision`.
- Python: `project_casks(raw: list) -> tuple[list[dict], list[str]]` (lines, refused paths), `project_kudu(files: dict[str, dict]) -> list[dict]`, `allowed(path: str) -> bool`.

- [ ] **Step 1: Failing tests** in `scripts/test_sync_catalog.py` (unittest): `test_keeps_only_read_fields`, `test_str_and_list_values` (upstream gives either), `test_refuses_dotdot_relative_outside_roots_and_mid_glob`, `test_refuses_broad_glob` (`~/Library/Caches/*`), `test_drops_rmdir`, `test_sorted_by_token`, `test_kudu_skips_cleanup_action_and_needs_admin`, `test_check_exits_0_on_304` (fetch function injected).
- [ ] **Step 2: Run** `python3 -I scripts/test_sync_catalog.py` — fails.
- [ ] **Step 3: Implement** with the standard library only. `--check` sends `If-None-Match`/`If-Modified-Since`, compares Kudu's commit with `git ls-remote https://github.com/AdventDevInc/kudu HEAD`, exit 0 same / 1 differs / 2 error. `--write` replaces files through temp files and `os.replace`. Kudu files read: `apps, gaming, gpu-cache, system, browsers`; skip entries with `cleanupAction`, `needsAdmin`, `fileMatch`, `cacheReset`, `minAgeDays` (a folder move cannot honour an age) and `system` targets under `${TMPDIR}` (milestone 7 lists those). Chromium browsers expand to `base/{Default,Profile *}/<profile dir>`, `base/<shared dir>` and `cache`.
- [ ] **Step 4: Tests pass**, then `python3 -I scripts/sync-catalog.py --write`; read the printed summary (refused paths, dot-folders).
- [ ] **Step 5: Commit** `feat: snapshot Homebrew cask and Kudu cleanup data`.

### Task 2: The reader and its path rules

**Files:** Create `src/catalog/rules.rs`; modify `src/catalog/mod.rs`.

**Interfaces — Produces:**
```rust
pub struct Cask { pub token: String, pub apps: Vec<String>, pub quit: Vec<String>,
                  pub pkgutil: Vec<String>, pub launchctl: Vec<String>, pub zap: Vec<String> }
pub fn casks() -> &'static [Cask];                       // parsed once from include_str!
pub struct Roots<'a> { pub home: &'a Path, pub lib: &'a Path }
pub fn expand(pattern: &str, roots: &Roots) -> Vec<PathBuf>;   // only existing, allowed paths
pub fn is_profile_data(path: &Path, roots: &Roots) -> bool;    // browser, mail, password manager
```

- [ ] **Step 1: Failing tests:** `shipped_file_parses_and_is_not_empty`, `every_shipped_path_has_an_allowed_shape` (no `..`, absolute or `~`), `expand_finds_literal_and_last_component_glob`, `expand_drops_dotdot_relative_outside_roots_mid_glob_and_broad_glob`, `expand_maps_library_to_the_given_lib`, `expand_returns_a_symlink_itself_not_its_target`, `expand_drops_secret_dirs` (`~/.ssh`, `~/.gnupg`, `~/.aws`, `~/.kube`), `profile_data_paths_are_flagged`.
- [ ] **Step 2: Run** `cargo test catalog::rules` — fails.
- [ ] **Step 3: Implement.** `serde_json` per line; a bad line is skipped and logged. Glob matching is a small `*`-only matcher on one file name.
- [ ] **Step 4: Tests pass.**
- [ ] **Step 5: Commit** `feat: read the rule catalog behind the same path rules`.

### Task 3: Catalog parts on the Uninstall page (and G14)

**Files:** Modify `src/catalog/rules.rs`, `src/catalog/appsdata.rs`; docs: `docs/features.md`, `docs/safety.md`, the evidence design and plan (G14 no longer deferred), `docs/known-limits.md:13`.

**Interfaces — Produces:**
```rust
// rules.rs
pub fn cask_matches<'a>(casks: &'a [Cask], ids: &BTreeSet<String>, receipt_ids: &BTreeSet<String>,
                        token: Option<&str>, bundle_file: &str) -> Vec<&'a Cask>;
// appsdata.rs
pub const CATALOG_LABEL_PREFIX: &str = "listed by Homebrew cask `";
fn catalog_parts(matches: &[&Cask], roots: &Roots, have: &[AppPart]) -> Vec<AppPart>;
```
Matching: the Caskroom `token` (from `ManagedApp.id` `app:brew:<token>`) wins alone; else casks whose `quit` equals an id or `pkgutil` equals a receipt id exactly; of several, those whose `a` contains `bundle_file`, else all. A token matched by two installed bundles is dropped for both; a bundle with `shares_id` or an Apple id gets none.

Each part: `tier: Likely`, `warn: Some("Listed by Homebrew cask `<t>`; check it is not data you want")`, `PROFILE_WARN` when `is_profile_data`, `outside_home` by prefix. A launchctl label adds `<lib>/LaunchDaemons/<label>.plist`, `<lib>/LaunchAgents/…`, `~/Library/LaunchAgents/…` if present, so the existing `bootout` handling applies.

- [ ] **Step 1: Failing tests:** `matches_by_quit_id`, `matches_by_pkgutil_receipt`, `matches_by_caskroom_token`, `never_by_name`, `two_installed_bundles_drop_the_cask`, `catalog_rows_are_likely_warned_and_skip_bulk_marks`, `brew_owned_app_gets_zap_rows_and_its_command_has_no_zap` (G14), `shared_id_pair_gets_none`, `a_review_with_a_catalog_row_needs_y`.
- [ ] **Step 2: Run** `cargo test catalog` — fails.
- [ ] **Step 3: Implement**; `discover_apps` adds the parts after `receipt_parts` and `temp_parts`, never duplicating a path already listed.
- [ ] **Step 4: Tests pass.** Then `APP=Chrome cargo test real_machine_report -- --ignored --nocapture` and read the rows.
- [ ] **Step 5: Commit** `feat: an app's cask lists more of its files (G14)`.

### Task 4: Catalog leftovers

**Files:** Modify `src/catalog/leftovers.rs`, `src/catalog/appsdata.rs`.

**Interfaces — Produces:** `pub fn add_catalog_leftovers(found: &mut Vec<LeftoverGroup>, casks: &[Cask], index: &InstalledIndex, receipts: &ReceiptSet, roots: &Roots, running: &[PathBuf], now: i64)`.

A cask with at least one `quit` or `pkgutil` id, none installed (index, receipt), none of its `a` names installed, and existing zap paths becomes a group: reason `Homebrew's data lists these as <token>'s; <token> is not installed`, parts `Likely` and warned. Skipped: a path any installed app's cask lists, an Apple or protected path, a path already in a group, a group touched within `MIN_IDLE_DAYS`, anything running from it.

- [ ] **Step 1: Failing tests:** `uninstalled_cask_becomes_a_group`, `installed_id_or_name_suppresses_it`, `a_path_an_installed_cask_lists_is_shared`, `recent_group_is_not_listed`, `cask_without_ids_is_ignored`, `path_already_listed_is_not_repeated`.
- [ ] **Step 2–4:** fail, implement, pass.
- [ ] **Step 5: Commit** `feat: leftovers named by Homebrew's data`.

### Task 5: Kudu cache folders on Caches & Projects

**Files:** Modify `src/catalog/rules.rs`, `src/session/lists.rs:123` (`start_discovery`), `docs/features.md`.

**Interfaces — Produces:** `pub fn kudu_entries(home: &Path, have: &[ToolEntry]) -> Vec<ToolEntry>`: `Mode::Folder`, `tool` = rule name, `id` = `kudu:<rule id>:<relative path>`, existing paths only, none equal to, inside or containing a path in `have`.

- [ ] **Step 1: Failing tests:** `lists_existing_cache_folders`, `expands_chromium_profiles`, `skips_what_a_tool_entry_already_covers`.
- [ ] **Step 2–4:** fail, implement, pass.
- [ ] **Step 5: Commit** `feat: more application caches from Kudu's rules`.

### Task 6: Phase 1 review

- [ ] `scripts/check-crate.sh --allow-dirty` passes (the catalog is in the crate); note the binary size before and after.
- [ ] Code review of the phase's diff; fix findings; commit.

## Phase 2: cleanup targets

### Task 7: The extras list, and T1 old browser versions

**Files:** Create `src/catalog/extras.rs`; modify `src/targets.rs` (new `add_extra_groups`, `BuildSource.extras`), `src/session/lists.rs`, `src/session/flow.rs:148` (`part_warning` also reads extras), `src/catalog/mod.rs`.

**Interfaces — Produces:**
```rust
pub struct Extra { pub section: SectionKind, pub group: String, pub name: String, pub path: PathBuf,
    pub regen: String, pub note: Option<String>, pub kept: bool, pub warn: Option<String>,
    pub lock: Option<String>, pub command: Option<(String, CommandSpec)> }
pub struct ExtraCtx<'a> { pub home: &'a Path, pub apps_dirs: &'a [PathBuf], pub running: &'a [PathBuf],
    pub runner: &'a dyn CommandRunner, pub now: i64 }
pub fn discover_extras(ctx: &ExtraCtx) -> Vec<Extra>;
pub fn old_browser_versions(ctx: &ExtraCtx) -> Vec<Extra>;
```
Extras are read on the discovery thread; an extra's path goes to `Policy::allow_outside`'s list only if outside home (T1: `/Applications`), kept in its own set so the app pages' set does not replace it.

- [ ] **Step 1: Spike (stop if it fails).** Copy Chrome with `cp -Rc` to the scratchpad, remove a non-`Current` version folder from the copy, run `codesign --verify --deep --strict` before and after. If removal breaks the signature, ask the owner before building T1.
- [ ] **Step 2: Failing tests:** `never_offers_current_or_its_target`, `not_offered_while_app_runs`, `not_offered_when_folder_not_writable`, `one_row_per_old_version`, `extra_rows_keep_warn_lock_and_kept` (in `targets.rs`).
- [ ] **Step 3–4:** implement, pass. Section: `SectionKind::Tools`, group "Old browser versions".
- [ ] **Step 5: Commit** `feat: offer old browser versions`.

### Task 8: T2 Xcode DeviceSupport and T6 old CLI agent versions

**Interfaces — Produces:** `SectionKind::DeviceSupport`, `SectionKind::AgentVersions` (both `Page::Runtimes`); `device_support(ctx)`, `agent_versions(ctx) -> Vec<Extra>`.
T2: newest **2** per platform by numeric version, skipped while Xcode or `xcodebuild` runs, the kept count said in `note`. T6: for claude, cursor-agent, copilot: never the version `~/.local/bin/<agent>` resolves to, nor the newest **1** other; skipped while that agent runs; no link readable = offer nothing.

- [ ] Tests: `keeps_newest_two_per_platform`, `nothing_while_xcode_runs`, `keeps_link_target_and_one_more`, `no_link_offers_nothing`, `version_order_is_numeric` (`2.1.9` < `2.1.10`).
- [ ] Fail, implement, pass, commit `feat: old DeviceSupport and agent versions`.

### Task 9: T4 forgotten installers

**Interfaces — Produces:** `SectionKind::Installers` (`Page::Caches`, a fifth entry of `CACHES_TABS`, "Installers"); `installers(ctx) -> Vec<Extra>`.
`.dmg .pkg .mpkg .iso .xip`; `.zip` only when `unzip -Z1 <file>` (runner, timeout) lists a top-level `*.app/` or `*.pkg`. Places: `~/Downloads` (top and one folder down), iCloud Downloads (always `kept`, warned: removing it removes it from every device), Mail Downloads (installers only). `kept` when modified within 7 days; `lock` when held open (`read_open_files`, failure locks all); the delete job's guard (`Session::temp_guard`) asks again.

- [ ] Tests: `finds_each_extension_one_folder_down_not_two`, `zip_without_app_not_offered`, `recent_is_kept`, `open_file_is_locked`, `icloud_is_kept_and_warned`, `guard_refuses_an_installer_opened_after_review`.
- [ ] Fail, implement, pass, commit `feat: forgotten installers`.

### Task 10: T5 local AI models

**Interfaces — Produces:** `SectionKind::AiModels` (`Page::Runtimes`); `ai_models(ctx) -> Vec<Extra>`; command id `ollama:<name>`.
Hugging Face `~/.cache/huggingface/hub/{models,datasets,spaces}--*` per folder; LM Studio `~/.lmstudio/models/<publisher>/<model>` (locked while LM Studio runs); Whisper `~/.cache/whisper/*.pt`; Ollama from `ollama list`, `ollama rm <name>`, name through `safe_name` (extended to allow `:` and `/` only if `ollama` names need it, with its own test), never a folder move.

- [ ] Tests: `one_row_per_repo_model_and_file`, `ollama_rows_are_commands_with_listed_sizes`, `hostile_ollama_name_is_dropped`, `lm_studio_running_locks`.
- [ ] Fail, implement, pass, commit `feat: list local AI models`.

### Task 11: T8 firmware, T9 UTM and Tart, T10 Handoff clipboard

**Interfaces — Produces:** `firmware(ctx)`, `vm_caches(ctx)`, `clipboard_cache(ctx) -> Vec<Extra>`, all `SectionKind::Tools`.
T8: `*.ipsw` in the iTunes update folders and `~/Library/Group Containers/*.group.com.apple.configurator`, open file locked. T9: UTM cache and tmp folders (not while UTM runs), `~/.tart/cache` only (not while `tart` runs). T10: contents of `…useractivityd/shared-pasteboard`, `kept`.

- [ ] Tests: one found and one not-found per target; `tart_vms_is_never_offered`.
- [ ] Fail, implement, pass, commit `feat: firmware, VM caches and the clipboard cache`.

### Task 12: T7 iOS device backups

**Interfaces — Produces:** `device_backups(ctx) -> Vec<Extra>`: `SectionKind::Tools`, group "Device backups", one row per `MobileSync/Backup/<UDID>`, named from `Info.plist` (`Device Name`, `Last Backup Date`, `Product Version`; folder name if unreadable), `kept`, `warn: "may be the only backup of this device"`.

- [ ] Tests: `row_is_labelled_from_info_plist`, `backup_is_kept_and_needs_y`, `unreadable_plist_still_warns`.
- [ ] Fail, implement, pass, commit `feat: list device backups`.

### Task 13: Phase 2 review

- [ ] Run the app on this Mac, read each new section; docs (`features.md`, `safety.md`, `known-limits.md` with T3 and T12 deferred).
- [ ] Code review of the phase's diff; fix findings; commit.

## Phase 3: duplicate finder

### Task 14: The finder

**Files:** Create `src/dups.rs`; `cargo add blake3` after Context7.

**Interfaces — Produces:**
```rust
pub const MIN_DUPLICATE_BYTES: u64 = 5 * 1024 * 1024;
pub const KEEP_DEFAULT: Keep = Keep::Oldest;            // Oldest | Newest
pub const HEADER_HASH_BYTES: usize = 64 * 1024;
pub struct DupFile { pub path: PathBuf, pub size: u64, pub disk: u64, pub mtime: i64,
                     pub shares_with: Option<usize> }   // index of an earlier file with the same blocks
pub struct DupGroup { pub files: Vec<DupFile>, pub keep: usize }
pub fn find_duplicates(root: &Path, policy: &Policy, work: &Work, cancel: &AtomicBool) -> Vec<DupGroup>;
impl DupGroup { pub fn reclaimable(&self) -> u64 }      // distinct block owners minus one
```
Skips: under `MIN_DUPLICATE_BYTES`, symlinks, `.app` and other packages, `.git`, `node_modules`, photo libraries, `Library` under home, protected paths. Stages: size, 64 KiB hash, full hash. Sharing = same `(dev, ino)` or same `clone_facts().clone_id` with `refcnt > 1`. Runs on `bg::walk_pool()`.

- [ ] Tests: `equal_size_different_content_is_no_group`, `equal_content_is_a_group`, `clone_pair_reclaims_nothing` (`cp -c`), `hard_link_reclaims_nothing`, `below_minimum_ignored`, `packages_and_protected_skipped`, `cancel_stops`, `oldest_is_kept`.
- [ ] Fail, implement, pass, commit `feat: find duplicate files`.

### Task 15: Session state and the keep-one rule

**Files:** Create `src/session/dups.rs`; modify `session/{mod,poll,marks,flow,types}.rs`.

**Interfaces — Produces:** `Session::find_duplicates(dir: PathBuf)`, `Session::cancel_duplicates()`, `Session::poll_dups()`, `Session::toggle_duplicate(path: &Path)`, `Session::keep_duplicate(path: &Path)`, `Screen::Duplicates`. A group keeps one: `toggle_path` refuses the mark that would cover the last copy (itself or a marked folder above), and `open_review` adds a `Review::problems` line for any group left with none; a copy sharing blocks cannot be marked and says why.

- [ ] Tests: `cannot_mark_every_copy`, `marking_a_folder_holding_all_copies_is_refused_in_review`, `sharing_copy_is_not_markable`, `keep_moves_the_kept_copy`, `deleted_file_leaves_its_group`.
- [ ] Fail, implement, pass, commit `feat: duplicate groups in the session, never emptied`.

### Task 16: The page

**Files:** Create `src/bridge/dups.rs`, `src/front/dups.rs`; modify `bridge/{mod,snapshot}.rs`, `front/{app,keys,footer,icons}.rs`, `docs/keys.md`, `docs/features.md`, `README.md`.

**Interfaces — Consumes:** Task 15. **Produces:** `PageName::Duplicates`; `Command`s by row id only.
Explorer key `u` = find duplicates in the folder shown. Sidebar: "Duplicates" goes before "To Be Deleted", which moves from `9` to **`0`** (`PAGES` becomes 10). Rows are groups with copies beneath; columns, sort cycle, graph keys and filter as in the Explorer; `space` marks, `o` makes the row the kept copy, `Esc` cancels a running search.

- [ ] Tests: `tests/render.rs`-style render of the page, the progress state and the empty state; `digit_0_opens_to_be_deleted`; `session_is_ui_free`; `python3 -I scripts/smoke_pty.py target/debug/maccleanup`.
- [ ] Fail, implement, pass, commit `feat: the Duplicates page`.

### Task 17: Phase 3 review

- [ ] Try it on a sandbox folder of copies, clones and links; code review of the phase's diff; fix; commit.

## Phase 4: updater

### Task 18: Model, versions, Homebrew

**Files:** Create `src/updates/{mod,version,brew}.rs`.

**Interfaces — Produces:**
```rust
pub enum Source { Brew { token: String }, AppStore { url: String }, Sparkle { notes: Option<String> } }
pub enum Status { Update { newest: String, source: Source }, Current, NotChecked(String) }
pub fn version_gt(a: &str, b: &str) -> bool;                     // dotted numeric, then text
pub fn brew_outdated(brew: &Path, runner: &dyn CommandRunner) -> Result<Vec<(String, String)>, String>;
```
`brew outdated --cask --greedy --json=v2`; the update is a command row `brew upgrade --cask <token>` through the existing review and `CommandJob` (`y`).

- [ ] Tests from `tests/fixtures/updates/brew.json`: `parses_outdated_casks`, `broken_json_is_an_error`, `versions_compare_numerically`.
- [ ] Fail, implement, pass, commit.

### Task 19: Fetcher and App Store

**Files:** Create `src/updates/{fetch,appstore}.rs`; `cargo add ureq` after Context7 (check TLS backend, size, 1.100 build).

**Interfaces — Produces:**
```rust
pub trait Fetcher: Send + Sync { fn get(&self, url: &str) -> Result<(u16, Vec<u8>), String>; }
pub struct HttpFetcher;                                          // HTTPS only, 20 s, 4 MiB cap
pub fn app_store(app: &AppBundle, region: &str, f: &dyn Fetcher) -> Status;
```
Apps with `Contents/_MASReceipt`; `https://itunes.apple.com/lookup?bundleId=<id>&entity=desktopSoftware&country=<region>`, then `US`, then `entity=macSoftware`; link `macappstore://apps.apple.com/app/id<adamID>`.

- [ ] Tests (fake fetcher): `finds_newer_version`, `falls_back_to_second_region`, `not_found_is_not_checked`, `refuses_http_url`, `oversize_body_is_not_checked`.
- [ ] Fail, implement, pass, commit.

### Task 20: Sparkle

**Files:** Create `src/updates/sparkle.rs`; `cargo add quick-xml` after Context7.

**Interfaces — Produces:** `pub fn sparkle(app: &AppBundle, macos: &str, f: &dyn Fetcher) -> Status`.
`SUFeedURL` from `Info.plist`, HTTPS only; newest item with `sparkle:version` > `CFBundleVersion`, `minimumSystemVersion` ≤ this macOS, no `sparkle:channel`, not delta-only.

- [ ] Tests: `newest_eligible_item_wins`, `beta_channel_ignored`, `needs_newer_macos_ignored`, `http_feed_not_checked`, `garbage_and_non_utf8_feed_not_checked`, `version_as_attribute_or_element`.
- [ ] Fail, implement, pass, commit.

### Task 21: The Updates tab and `--offline`

**Files:** Create `src/session/updates.rs`; modify `cli.rs`, `bridge/lists.rs` (tabs for Uninstall: "Apps", "Updates"), `front/{list,keys,footer}.rs`, `targets.rs` (`SectionKind::Updates`), `docs/safety.md`, `docs/keys.md`, `README.md`, `docs/features.md`.

**Interfaces — Produces:** `Session::set_fetcher(Arc<dyn Fetcher>)` (none by default, so tests never reach the network), `Session::check_updates()`, `Cli.offline: bool`.
`u` on the tab checks. Before the first check of a session a dialog says what is sent (App Store bundle ids to Apple; a request to each app's own feed) and needs an explicit yes. One request at a time per host. Rows: update → "Open in App Store" / "Open the app" / the brew command row; Sparkle rows say "update may exist". `--offline`: the tab says so and nothing is sent.

- [ ] Tests: `nothing_is_fetched_before_consent`, `offline_makes_no_call`, `brew_row_is_a_command_needing_y`, `rows_say_may_exist_for_sparkle`.
- [ ] Fail, implement, pass, commit `feat: the Updates tab`.

### Task 22: Phase 4 review and wrap-up

- [ ] Code review of the phase's diff; fix; commit.
- [ ] Full gate (Global Constraints plus smoke and `check-crate.sh`); `CLAUDE.md` code map and network note; the spec's status line, its `FakeRunner` line under Tests (it is a fake `Fetcher`); commit.

## Built 2026-12-22: rulings and deferred minors

- Ruling: branch milestone-9 instead of a worktree — previous milestones merged from branches — nothing
- Ruling: casks without zap paths are not shipped — nothing reads them — none
- Ruling: catalog leftovers need program gone (launch items) and no vendor app — found a false positive (dropbox-dash) — fewer leftovers
- Ruling: Kudu com.apple.*, DeviceSupport, firmware left out in the reader — phase 2 treats them more carefully — fewer rows
- Final: minor (deferred): phase1 M3 dead gcloud Kudu rule; M5 ids_of walks app bundles twice; M6 Safari plist row may show unmarkable
- Task 7: Ruling: codesign spike on a clone of Chrome: signature still valid (and spctl accepts) after removing the non-Current version — shipped — if wrong for another browser, that app needs reinstalling
- Task 7: Ruling: browser_dirs is empty until the front end sets it (like temp roots) — tests read the real /Applications otherwise
- Task 9: Ruling: Policy offers a listed (temp_allowed) file inside iCloud Drive's Downloads, nothing else under Mobile Documents — the spec lists those installers — if wrong, a listed installer could leave every device (it is kept, warned, needs y)
- Task 9: Ruling: evicted (dataless) iCloud files are not listed — nothing to free and reading one downloads it
- Final: minor (deferred): extra targets are read once per session, so `r` does not re-check open installers (the delete job does)
- Task 10: Ruling: ollama names are checked with safe_name after turning the first ':' into '/' (safe_name unchanged); frees = listed size with a note that models can share data — if wrong, the figure overstates
- Task 11: Ruling: UTM rows also skipped while QEMULauncher runs
- Final: Ruling: the review fixes were written with their tests in one step, red only checked for C1 (mutation) — if wrong, a test may not pin its fix
- Final: Ruling: ollama rows are listed only while a local ollama process runs — `ollama list` would start the app — if wrong, models stay hidden until Ollama is open
- Final: Ruling: Edge/Brave signing after removing an old version is unverified (Chrome only) — if wrong, that browser needs reinstalling
- Final: minor (deferred): phase2 M1 failed `ps` reads as nothing running; M2 no list-time lsof lock on HF/Whisper/UTM/Tart/backup/agent rows (delete guard still refuses); M3 symlinked base folders defeat the lock; M5 zip with any top-level app counts; M6 recent uses mtime only; M7 UTM caches listed twice; M8 Ollama tags sharing an ID counted twice; M9 part_warning returns early; M10 misplaced doc comment; extras have no busy indicator
- Task 16: Ruling: the page reuses the cleanup list (no bridge/dups.rs or front/dups.rs); the kept and shared copies are `kept` rows, so header marks take the rest — if wrong, the page differs from the Explorer columns in small ways (no tabs, list sort)
- Task 15: Ruling: a copy is "shared" when it repeats an earlier file's blocks; the first of the pair stays markable — if wrong, marking it frees nothing while the clone remains
- Task 17: Ruling: every member of a clone or hard-link set is locked (replaces the earlier "first of the pair stays markable") — if wrong, a clone set cannot be removed from this page
- Final: Ruling: I4 a folder holding every copy of a file stays refused, as the spec says — if wrong, the owner wants a warned y-only path instead
- Final: minor (deferred): phase3 M1 restore not reflected; M2 r rescans home before searching again; M4 o changes the group's key (fold state); M6 Esc swallowed while a list builds; M7 toggle_duplicate used by tests only; M8 groups cloned per list build; M9 one group hashed at a time; M11 message wording only for Library
- Task 19: Ruling: ureq's default TLS (aws-lc-rs) kept; rustls deprecates its ring provider — if wrong, cargo install builds a large C library that ring would have avoided (no cmake needed: cc builder)
- Task 21: Ruling: brew outdated runs with HOMEBREW_NO_AUTO_UPDATE=1 (auto-update exceeds a query's time) — if wrong, the list lags the last brew update
- Task 21: Ruling: a brew row is dropped after its command ran even if it failed — if wrong, the user presses u again to see it
- Task 21: Ruling: no cancel for a running check (at most 20 s per app, on its own thread) — if wrong, a slow network leaves the status line busy
- Task 21: Ruling: App Store region comes from AppleLocale, not the store account — if wrong, a different storefront's version is compared
- Task 22: phase 4 review 0 Critical, 7 Important (all fixed, 5 new tests seen red first), 11 Minor
- Final: Ruling: --offline does not stop Docker's busybox pull or brew upgrade; the docs say so instead of refusing the helper build — if wrong, the owner expects --offline to mean no traffic at all
- Final: Ruling: a cask older than or equal to the installed app, or version `latest`, is not listed — if wrong, a `latest` cask can only be upgraded from the terminal
- Final: minor (deferred): phase4 M1 a brew-up mark survives a check that no longer lists it; M2 same token in two Homebrews shares an id; M3 a removed app keeps its row, uninstall+upgrade both markable; M4 Apple's App Store apps skipped silently; M5 'update in the App Store' ignores minimumOsVersion; M6 no length cap on feed text; M7 numeric XML references dropped; M9 a marked app shows marked on Updates but cannot be unmarked there; M10 update group fold key; plist parsing for the question runs on the UI thread
