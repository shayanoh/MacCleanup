# Uninstall and Leftovers evidence (milestone 8) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the Uninstall and Leftovers pages find more of what an app really leaves (by exact evidence only) and make the one password prompt do everything a removal needs, refusing items that changed after the review.

**Architecture:** The elevated step (`elevate.rs`) grows from "a pair per item" to "a record of four `argv` items per item" with a fixed set of ops and an identity guard inside the constant script. New evidence sources are small modules under `catalog/` (`receipts.rs`, `knownapps.rs`, plus extra rules in `appfiles.rs`, `leftovers.rs`) that feed the existing `AppPart` / `LeftoverGroup` / `TRow` machinery, so marks, review, `Policy` and "a mark belongs to the path" apply unchanged.

**Tech Stack:** Rust 2024, `plist` 1.10 and `serde_json` (already dependencies), `tempfile` sandboxes, `FakeRunner`; `security-framework` (G3 only, via `cargo add`).

**Spec:** `docs/superpowers/specs/2026-12-21-uninstall-leftovers-evidence-design.md` (the design; every open question is answered). Builds on `docs/superpowers/specs/2026-11-07-uninstaller-leftovers-design.md`. Safety rules: `CLAUDE.md`. Gaps being closed: `docs/known-limits.md` ("Uninstall and Leftovers, known gaps").

## Global Constraints

- Every new path is offered only by an exact rule (exact id, exact name, receipt entry, anchored known-apps entry, a bundle's own `CFBundleIdentifier`). **No substring matching anywhere.** "When unsure, list nothing."
- The elevated script stays **constant**; data reaches it only as `argv` items quoted with `quoted form of`. Rust re-validates every record just before the call; the identity guard runs inside the script after the password. The app never asks for, reads or stores a password.
- Identity key = `st_dev:st_ino:st_birthtime:file type` from `lstat` (script: `stat -f '%d:%i:%B:%HT'`). No size, no mtime.
- Ops are exactly: `bootout`, `mv`, `put`, `run`. `bootout` only for `/Library/LaunchDaemons` items, target `^system/[A-Za-z0-9._-]+$`, label from the plist's `Label`. Agents use `gui/<uid>/<label>` as the user through the normal tool-command path.
- Everything outside home stays protected by default and is unlocked only for the paths a rule found (`Policy::allow_outside`, or `allow_temp` for the `C`/`T` entries, which never reach the elevator). `/usr` (except receipt-listed `/usr/local` paths), `/System`, `/bin`, `/sbin`, `/Library/Apple`, every `com.apple.*` stay protected.
- Only **Certain** parts are bulk-marked. Name variants, a receipt's second part, the `/usr/local` part and Profile data are `kept` by default (skipped by every bulk mark, markable one by one).
- A review holding a **Profile data** row is confirmed only by `y` (`Consent::DefaultKey` refused by `Session::confirm` and `to_irreversible`).
- Minimum lengths and caps: ids and names used for matching are 5 characters or more; native-messaging manifest 64 KiB; config-hint file 1 MiB; leftover idle period 30 days; `NativeMessagingHosts` manifest regular file only, not a symlink.
- Closed lists: channel words `stable`, `beta`, `nightly`, `preview`, `dev`, `canary`; generic-word refusals `Library`, `Data`, `Cache`, `Shared`, `Common`, `Support`, `Resources`.
- Nothing slow on the UI thread: receipts, `mdls`, entitlements run on the discovery thread, once per session ("pages read once"); every external program goes through `CommandRunner` (`FakeRunner` in tests, fixtures in `tests/fixtures/pkgutil/`).
- Tests touch only `tempfile` sandboxes and a throwaway `HOME`; real `osascript`, `launchctl`, `port`, `pkgutil` never run in tests.
- Dependencies only with `cargo add`. `cargo fmt`, `cargo clippy --all-targets -- -D warnings` and `cargo test` clean before every commit. `session_is_ui_free` stays green.
- Commits: one per task, blanket permission for this repo. End each message with `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>` and `Claude-Session: https://claude.ai/code/session_01UjGLoLpwGGJMsL9ywS4DFb`.

## Review Focus

Inputs the design implies but no single task's tests would otherwise exercise, most likely first. Each line is pinned by a test in the task named in brackets.

1. **A tool that fails or times out must never turn into a leftover** (`pkgutil`, `mdls`, `lsof`, Spotlight, a plist that is huge, binary or not a plist at all): absence is never proved by a failure; the group is not listed. [Tasks 15, 17, 13, 10]
2. **A cancelled or half-run elevated batch**: `bootout` ran but the item was refused by the guard, or the prompt was cancelled after some records. The filesystem decides each item's outcome, the manifest entry written before the move stays correct, nothing is reported moved that is not. [Tasks 1, 2, 3]
3. **Hostile receipt data**: `--files` entries that are absolute, contain `..`, are non-UTF-8, resolve through a symlink out of the allowed root, or name `/` or a standard folder itself. They are dropped, never offered. [Tasks 15, 16, 18]
4. **Case-insensitive volumes**: ids differing only in case (`.sfl2` is the lowercased id; `Foo.app` vs `foo.app`; `Application Support/Foo`), so matching is case-insensitive where the filesystem is, and a case-only difference never creates a second group or a false leftover. [Tasks 7, 14, 29]
5. **Restore into a changed world**: `put` when the original path now exists, when the original parent was replaced by a symlink, or from a manifest written by an older build. The restore refuses and says why; it never overwrites. [Tasks 4, 5]

## File Structure

| File | Responsibility |
|---|---|
| `src/elevate.rs` | `ElevatedOp` records, constant script, `validate`, identity keys, `bootout`/`mv`/`put`/`run` |
| `src/softdelete.rs`, `src/session/flow.rs` | `HeldItem` owner fields, elevated restore, "changed since the review" outcome |
| `src/catalog/appfiles.rs` | `AppPart` rules for locations (B, C, G4 to G9) |
| `src/catalog/receipts.rs` (new) | `pkgutil` reader, `Receipt`, orphan test, strict/other split (E, G1) |
| `src/catalog/knownapps.rs` (new) | constant table, anchored id match (D) |
| `src/catalog/leftovers.rs`, `apps.rs`, `appsdata.rs`, `appmgr.rs`, `apppolicy.rs` | leftover evidence, index, discovery, manager commands, allowed roots |
| `src/catalog/sdkids.rs` (new, small) | shared SDK id list (F4), vendor-protected prefixes (G15) |
| `src/session/{marks,flow,lists}.rs`, `src/bridge/`, `src/front/{list,dialogs}.rs` | tiers, Profile data `y`, finish line, helper folding |
| `tests/fixtures/pkgutil/` (new) | recorded `pkgutil` output |
| `docs/` | `development.md` manual list, `safety.md`, `features.md`, `known-limits.md`, `keys.md` when a key is added |

## Task template (every task below ends with the Close-out step)

**Close-out:** run the task's tests and see them pass; `cargo fmt`; `cargo clippy --all-targets -- -D warnings`; `cargo test` (full); update the documents the task names (always a line under **Unreleased** in `CHANGELOG.md`, and `CLAUDE.md` / `docs/*` as listed); commit with the task's message.

Every task's first step is: **read the files it lists, find the existing tests beside the code, and copy their sandbox style.** Signatures below are new interfaces; anything not defined here already exists and must be called as it is.

---

## Phase 1: the elevated step (A)

### Task 1: Identity guard (A1)

**Files:** Modify `src/elevate.rs`, `src/session/flow.rs` (result wording), `docs/safety.md`, `CHANGELOG.md`. Tests beside `elevate.rs`.

**Interfaces:**
- Produces: `pub fn identity_key(path: &Path) -> Result<String, ElevateError>` (`lstat`: `"{dev}:{ino}:{birthtime_secs}:{type}"`, type from the same names `stat -f %HT` prints: `Regular File`, `Directory`, `Symbolic Link`); `ElevatedMove { from, to, key: String }`; `Elevator::move_all` keeps `Result<(), ElevateError>` (the caller trusts the filesystem, not a report); the caller detects "left in place and its key differs from the booked one" itself with `identity_key`.

- [ ] **Step 1: Write failing tests** `identity_key_is_stable_for_same_object`, `identity_key_differs_for_swapped_symlink` (replace a dir by a symlink to it: type and inode differ), `identity_key_ignores_contents_changes` (write inside a folder, key unchanged), `script_checks_key_before_mv` (the constant script text contains the `stat -f '%d:%i:%B:%HT'` comparison before `/bin/mv`), `fake_runner_argv_carries_key_as_third_item_per_record`, `hostile_names_stay_quoted` (quote, newline, leading `-` in `from`).
- [ ] **Step 2: Implement** `identity_key`; extend `SCRIPT` so each record is `[ "$(/usr/bin/stat -f '%d:%i:%B:%HT' f)" = key ] && /bin/mv -- f t && /usr/sbin/chown -R owner t`; the key is read in Rust in `move_all` right before the prompt (`validate` keeps all its checks). An item whose key differs at the script is left in place. In `flow.rs`, an item still at its original path whose current key differs from the one booked becomes the result line `changed since the review, look again`.
- [ ] **Step 3: Test the caller** `review_result_says_changed_when_item_swapped_after_review` with `FakeElevator` that leaves the item in place and a swapped object.
- [ ] **Step 4: Close-out.** Docs: `docs/safety.md` (guard), `CLAUDE.md` `elevate.rs` description. Commit `feat: identity guard in the elevated move`.

### Task 2: Record format and `bootout` for daemons (A2, F1)

**Files:** Modify `src/elevate.rs`, `src/session/flow.rs`, `src/catalog/leftovers.rs` (plist `Label` reader reuse), `docs/known-limits.md` (remove the bootout line), `docs/superpowers/specs/2026-11-07-uninstaller-leftovers-design.md` (correct the "bootout" deviation line), `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub enum ElevatedOp { Bootout { target: String }, Mv { from: PathBuf, to: PathBuf, key: String }, Put { from: PathBuf, to: PathBuf, uid: u32, gid: u32 }, Run { program: PathBuf, name: String } }` and `Elevator::run_batch(&self, ops: &[ElevatedOp]) -> Result<(), ElevateError>`; `move_all` becomes a thin wrapper that builds `Mv` records. `pub fn daemon_label(plist: &Path) -> Option<String>` (plist read as data, `Label` key, must match `^[A-Za-z0-9._-]+$`).
- Consumes: Task 1 `identity_key`.

- [ ] **Step 1: Write failing tests** `script_has_exactly_four_ops` (the script text names `bootout`, `mv`, `put`, `run` and ignores others), `unknown_op_is_ignored_by_script`, `bootout_only_for_library_launchdaemons` (an item in `~/Library/LaunchAgents` or `/Library/LaunchAgents` gets no `Bootout`), `bootout_target_rejects_bad_label` (`system/a b`, `system/../x`), `label_comes_from_plist_not_file_name`, `argv_order_bootout_before_mv_for_same_item`, `bootout_failure_does_not_stop_batch`, `file_left_when_daemon_still_running_after_failed_bootout` (spec: moved anyway only if the process is not running), `agent_bootout_runs_as_user_through_command_runner` (`launchctl bootout gui/<uid>/<label>`, before the folder moves).
- [ ] **Step 2: Implement** the four-item record (`op a b key`) in the constant script and `validate` per op (shapes in the design's A2 table). `bootout` failure is reported, never fatal. The "is the daemon still running" check uses `launchctl print system/<label>` through `CommandRunner` before the move decision.
- [ ] **Step 3: Close-out.** Docs: `CLAUDE.md` (the "Never ask for a password" paragraph and the `elevate.rs` description: ops and identity key), `docs/safety.md`, `docs/known-limits.md`. Commit `feat: launchctl bootout through the password prompt`.

### Task 3: `port uninstall` through the prompt (A3, F2)

**Files:** Modify `src/elevate.rs`, `src/catalog/appmgr.rs` (expose resolved program paths), `src/session/flow.rs`, `src/bridge/dialogs.rs` and `src/front/dialogs.rs` only for the row text, `docs/features.md`, `docs/known-limits.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `Managers::port_programs(&self) -> Vec<PathBuf>`; `ElevatedOp::Run` validated against it. A MacPorts app's `ReviewCommand` carries a flag `by_password_step: bool` (the review row says "asks for your password, cannot be cancelled once started").
- Consumes: Task 2 record format.

- [ ] **Step 1: Write failing tests** `run_requires_resolved_port_path`, `run_rejects_symlinked_program`, `run_rejects_unsafe_name` (`safe_name` fails), `run_record_comes_after_mv_records`, `brew_stays_a_normal_tool_command`, `port_result_decided_by_bundle_gone` (a `FakeElevator` that reports success while the bundle still exists is a failure; the reverse is a success), `review_row_text_for_port_says_cannot_be_cancelled`.
- [ ] **Step 2: Implement** the `Run` op and its place in the batch (one prompt per review); remove the user-level `port uninstall` command path for MacPorts apps only.
- [ ] **Step 3: Close-out.** Commit `feat: port uninstall in the same password batch`.

### Task 4: Owner and mode in the manifest (A4, D12)

**Files:** Modify `src/softdelete.rs` (`HeldItem`, `reserve`), `docs/safety.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `HeldItem { uid: u32, gid: u32, mode: u32, elevated: bool }`, all `#[serde(default)]`; `reserve` reads the top level with `lstat` before the move; `elevated` is set by the caller when the move needs the password (`Holding::mark_elevated(&self, id: &str)` or an extra `reserve` argument, the implementer's choice, one place only).

- [ ] **Step 1: Write failing tests** `old_manifest_without_new_fields_loads_and_restores_as_before`, `new_entry_records_uid_gid_mode`, `elevated_flag_round_trips`, `unknown_fields_are_ignored_by_older_reader` (deserialize with a struct lacking them), `restore_of_user_writable_original_unchanged`.
- [ ] **Step 2: Implement** the fields and `lstat` reads (errors surface, never `0`-fill silently; a failed `lstat` leaves `elevated=false` and the owner fields at their defaults with a log line).
- [ ] **Step 3: Close-out.** Commit `feat: the holding manifest records owner and mode`.

### Task 5: Restore of root-owned items through `put` (A4, F3)

**Files:** Modify `src/softdelete.rs`, `src/session/flow.rs`, `src/elevate.rs`, `src/bridge/dialogs.rs`, `src/front/dialogs.rs` (restore dialog text: the review's "asks for your password" text plus one line "this is a restore"), `docs/known-limits.md` (replace the restore gap by the approximation: a restored tree gets the top level's `uid:gid`), `docs/features.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `Holding::restore_plan(&self, id: &str) -> Result<RestorePlan, HoldError>` where `enum RestorePlan { Direct, NeedsPassword { from: PathBuf, to: PathBuf, uid: u32, gid: u32 } }`; `ElevatedOp::Put`'s `uid`, `gid` (defined in Task 2) are validated as numbers. Script: refuses if `b` exists, `mv`, then `chown -R uid:gid`.
- Consumes: Task 4 fields, Task 2 `Put`.

- [ ] **Step 1: Write failing tests** `restore_plan_direct_for_non_elevated_item`, `restore_plan_needs_password_when_parent_unwritable`, `put_refuses_when_original_exists` (Review Focus 5), `put_refuses_when_original_parent_is_a_symlink`, `put_destination_must_pass_policy`, `cancelled_prompt_shows_manual_commands` (exact `sudo mv` and `chown uid:gid` lines, slots untouched), `restore_of_old_manifest_item_is_direct`.
- [ ] **Step 2: Implement** `restore_plan`, the dialog and the session call; the manual-commands dialog is the existing one.
- [ ] **Step 3: Close-out.** Commit `feat: restore gives root-owned items back to root`.

### Task 6: Checkpoint, real prompt on a Mac (manual, owner-run)

**Files:** Modify `docs/development.md` (write the list as a numbered manual checklist with expected results).

- [ ] **Step 1: Write the checklist** from the design's "Manual, real prompt" bullet: accept; cancel; no GUI session; item swapped for a symlink after the review (guard refuses); daemon `bootout` then move; restore of a daemon (owner `root:wheel`, loads again); `port uninstall` of a small port; restore of a root-owned item fails today on an old build (confirms D12).
- [ ] **Step 2: Ask the owner to run it on a throwaway app and daemon**; record the outcome in the same document. Do not start Phase 3 receipts (Task 19) before this passes. Commit `docs: manual test list for the elevated step`.

## Phase 2: exact-id locations and small items (B, C, F4 to F6)

### Task 7: Exact-name locations (B, first part)

**Files:** Modify `src/catalog/appfiles.rs`, `src/catalog/apps.rs` (executable names of the app and nested helpers), `src/catalog/apppolicy.rs`, `docs/features.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `fn crash_and_diagnostic_parts(app: &AppBundle, nested_exes: &[String], roots: &LocRoots) -> Vec<AppPart>`; `pub struct LocRoots { home: PathBuf, lib: PathBuf, sys_lib: PathBuf }` (tests use sandboxes; if `parts_of` already has such a pair, extend it instead).

- [ ] **Step 1: Write failing tests**, each with found and not-found: `diagnostic_report_starts_with_exe_then_date` (`Foo_2026-12-16-203839_Kratos.diag` found; `Foo2_2026-...`, `Foo_notadate`, `xFoo_2026-12-16-...` not), `crash_reporter_plist_exe_underscore_uuid` (36-char UUID only), `recent_documents_sfl_lowercased_id_sfl2_and_sfl3`, `nsurlsessiond_downloads_exact_id`, `autosave_information_exact_id_both_places`, `sdk_per_id_subfolder_only` (`com.crashlytics.data/<id>` found, the SDK folder itself never), `shipit_and_synced_preferences_exact`, `case_difference_matches_on_case_insensitive_volume_only_once` (Review Focus 4: an id in a different case yields one part, not two).
- [ ] **Step 2: Implement** exact-name rules with the location table of design B (rows 1 to 3, 5, 7, 9); `/Library` ones are `outside_home` and offered through `allow_outside`.
- [ ] **Step 3: Close-out.** Commit `feat: crash reports, recent documents and other exact-id locations`.

### Task 8: Bundle-evidence plug-in folders (B, second part)

**Files:** Modify `src/catalog/appfiles.rs`, `docs/features.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `fn bundle_evidence_parts(app_id: &str, nested: &BTreeSet<String>, roots: &LocRoots) -> Vec<AppPart>` over `PreferencePanes`, `Internet Plug-Ins`, `Services`, `Screen Savers`, `QuickLook`, `Spotlight`, `Components` (home and `/Library`), `Input Methods`, `Audio/Plug-Ins/{Components,VST,VST3}`, `Digidesign`: a bundle whose own `CFBundleIdentifier` equals the id or starts with `<id>.`.

- [ ] **Step 1: Write failing tests** `plugin_bundle_with_matching_identifier_found`, `file_name_alone_is_not_evidence` (name matches, plist id differs: not found), `identifier_prefix_needs_dot_boundary` (`<id>x` not), `unreadable_or_binary_info_plist_is_skipped` (Review Focus 1), `standalone_plugin_without_app_is_not_a_leftover_group`.
- [ ] **Step 2: Implement** reading the bundle's `Contents/Info.plist` with the `plist` crate; any read error means "not evidence".
- [ ] **Step 3: Close-out.** Commit `feat: plug-in folders found by their own bundle id`.

### Task 9: Per-user cache and temp folders (B, third part)

**Files:** Modify `src/catalog/appfiles.rs`, `src/catalog/tempfiles.rs` (reuse `temp_roots`, `offer`), `src/session/lists.rs` or wherever `set_temp_roots` roots reach the apps lookup, `docs/features.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `fn temp_parts(id: &str, roots: &TempRoots) -> Vec<AppPart>` with `AppPart.outside_home = true` but flagged temp so `Session::poll_apps` calls `Policy::allow_temp`, never `allow_outside`.

- [ ] **Step 1: Write failing tests** `entry_named_id_or_id_dot_something_found`, `id_prefix_without_dot_not_found` (`<id>x`), `root_owned_or_unwritable_entry_not_offered`, `socket_symlink_fifo_not_offered`, `locked_entry_is_shown_locked` (with `FakeRunner` `lsof`), `never_reaches_the_elevator` (`Policy::is_temp_entry` true, a refused move is a plain failure), `entry_shows_in_both_temp_section_and_app_group_and_mark_follows_path`.
- [ ] **Step 2: Implement** using the existing temp rules; no new elevation path.
- [ ] **Step 3: Close-out.** Commit `feat: per-user cache and temp entries of an app`.

### Task 10: UUID-named containers (C, D3)

**Files:** Modify `src/catalog/appfiles.rs`, `src/catalog/leftovers.rs`, `docs/features.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub fn container_identifier(dir: &Path) -> Option<String>` (reads `<dir>/.com.apple.containermanagerd.metadata.plist`, key `MCMMetadataIdentifier`; the file must be a regular file, not a symlink; size cap 1 MiB).

- [ ] **Step 1: Write failing tests** `uuid_container_joins_app_by_identifier`, `nested_helper_identifier_joins_too`, `other_identifier_not_joined`, `unreadable_plist_and_missing_key_are_none` (Review Focus 1), `symlinked_metadata_file_refused`, `leftover_from_uuid_container_passes_same_checks_as_named` (id-shaped, not installed, not Apple's, idle 30 days, nothing running), `leftover_reason_line_says_container_metadata_names_id`.
- [ ] **Step 2: Implement** only for directories whose name is a UUID.
- [ ] **Step 3: Close-out.** Commit `feat: UUID containers found by their metadata plist`.

### Task 11: Shared SDK ids (F4)

**Files:** Create `src/catalog/sdkids.rs`; modify `src/catalog/leftovers.rs`, `src/catalog/mod.rs`, `src/session/marks.rs` (bulk skip), `src/front/list.rs` (dimmed with reason), `docs/known-limits.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub const SHARED_SDK_IDS: &[&str]` (`com.crashlytics`, `com.install4j`, `io.sentry`, `com.segment`, `org.sparkle-project`, `com.google.SoftwareUpdate`, `com.google.Keystone`); `pub fn shared_sdk(id: &str) -> bool` anchored (equal, or starts with `<entry>.`); `LeftoverGroup::note: Option<String>` ("shared SDK data other software may use").

- [ ] **Step 1: Write failing tests** `crashlytics_data_group_is_dimmed_with_reason`, `still_markable_one_by_one`, `bulk_mark_skips_it`, `lookalike_id_not_matched` (`com.crashlytics2`).
- [ ] **Step 2: Implement** and show the note on both front ends through the shared row model (no front-end rule).
- [ ] **Step 3: Close-out.** Commit `feat: shared SDK data is listed dimmed and never bulk-marked`.

### Task 12: Re-read the app list on `r` (F5)

**Files:** Modify `src/session/mod.rs` (`rescan_everything`), `src/session/lists.rs`, `src/session/flow.rs` (index update after a removed bundle), `docs/known-limits.md`, `docs/keys.md` only if `r` text changes, `CHANGELOG.md`.

- [ ] **Step 1: Write failing tests** `rescan_everything_restarts_apps_discovery`, `showing_the_page_does_not_re_read` (pages-read-once rule), `pages_show_reading_apps_while_it_runs`, `removed_bundle_id_leaves_index_at_once`, `index_removal_keeps_other_apps`.
- [ ] **Step 2: Implement** by calling `start_apps_discovery` from `rescan_everything`; after a review that moved an app bundle, drop its id from the live `InstalledIndex` in the same step as `forget_dir`.
- [ ] **Step 3: Close-out.** Commit `fix: r re-reads the app list`.

### Task 13: Unreadable `Info.plist` falls back to Spotlight (F6)

**Files:** Modify `src/catalog/apps.rs` (`build_index_with`), `docs/known-limits.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `fn id_from_mdls(runner: &dyn CommandRunner, bundle: &Path) -> Option<String>` (`mdls -name kMDItemCFBundleIdentifier -raw`; `(null)` and non-id output are `None`).

- [ ] **Step 1: Write failing tests** `unreadable_plist_listed_with_mdls_id`, `mdls_null_keeps_name_in_unreadable`, `mdls_failure_keeps_name_in_unreadable` (Review Focus 1), `mdls_called_once_per_bundle_on_discovery_thread`.
- [ ] **Step 2: Implement** with `FakeRunner`.
- [ ] **Step 3: Close-out.** Commit `fix: read an app's id from Spotlight when its Info.plist is unreadable`.

## Phase 3: known data folders (D)

### Task 14: Known-apps table and Profile data (D4, D13)

**Files:** Create `src/catalog/knownapps.rs`; modify `src/catalog/mod.rs`, `src/catalog/appfiles.rs` (`AppPart` gains `kept: bool` and `warn: Option<String>`; fix every struct literal), `src/session/flow.rs` (`Session::confirm`, `to_irreversible`), `src/session/marks.rs`, `src/bridge/dialogs.rs`, `src/front/dialogs.rs`, `docs/safety.md`, `docs/features.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub struct KnownApp { id: &'static str, folders: &'static [(Base, &'static str)] }`, `pub enum Base { UserLibrary, SysLibrary }`, `pub fn folders_for(app_id: &str) -> Vec<(Base, &'static str)>` (anchored: equal, or starts with `<key>.`, or ends with `.<key>`; key and id at least 5 characters); `AppPart { kept, warn }`; the review's own flag `needs_y` is true when any row has `warn` of kind Profile data (find where commands force `y` today and add the same gate, not a key-map rule).
- Seed entries (each verified on a real Mac before it ships, and covered by a test): Chrome (`Application Support/Google/Chrome`, `Caches/Google/Chrome`), Edge (`Application Support/Microsoft Edge`), Brave (`Application Support/BraveSoftware/Brave-Browser`), Firefox (`Application Support/Firefox`, `Caches/Firefox`), Arc (`Application Support/Arc`, `Caches/Arc`), Zoom (`Application Support/zoom.us`), Slack, Discord, VS Code (`Application Support/Code`), Spotify. Channels (Beta, Canary) are separate entries, never wildcards.

- [ ] **Step 1: Write failing tests** `anchored_match_found`, `com_evil_jetbrainsapp_refused`, `id_shorter_than_5_refused`, `missing_folder_not_added`, `never_attaches_vendor_folder_dotfile_or_library_root`, `profile_row_is_kept_and_skipped_by_bulk_mark`, `profile_row_has_warning_line`, `confirm_refuses_default_key_for_profile_review` and `to_irreversible_refuses_it` (beside the existing command tests), `case_difference_in_id_matches_once` (Review Focus 4).
- [ ] **Step 2: Implement** the table (data only: exact relative paths, no search terms) and the `y` gate.
- [ ] **Step 3: Manual**: for each seed entry, confirm the folder exists on a real Mac or drop the entry; note which were checked in `docs/features.md`.
- [ ] **Step 4: Close-out.** Commit `feat: known data folders of large apps (Profile data, y to confirm)`.

## Phase 4: receipts (E)

### Task 15: The `pkgutil` receipt reader (E, speed rule)

**Files:** Create `src/catalog/receipts.rs`, `tests/fixtures/pkgutil/` (recorded `--pkgs-plist`, `--pkg-info-plist`, `--files` of a bundle receipt, a receipt without a bundle, an app installed elsewhere, a shared vendor folder); modify `src/catalog/mod.rs`, `src/catalog/appsdata.rs`, `docs/development.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub struct Receipt { id: String, install_location: PathBuf, installed: i64, version: String, volume: PathBuf, files: Vec<PathBuf> }`; `pub struct ReceiptSet { receipts: Vec<Receipt>, ok: bool }`; `pub fn read_receipts(runner: &dyn CommandRunner, only: Option<&[String]>) -> ReceiptSet` (`--pkgs-plist`, then `--pkg-info-plist` and `--files` per id with a small fixed parallelism; run once on the discovery thread); `impl Receipt { pub fn app_bundles(&self) -> Vec<PathBuf>; pub fn is_apple(&self) -> bool }`. `files` keeps only normalised relative entries: entries that are absolute, contain `..`, or are not UTF-8 are dropped and counted.

- [ ] **Step 1: Write failing tests** with the fixtures: `parses_ids_and_info`, `files_are_joined_to_install_location`, `hostile_entries_dropped` (absolute, `..`, non-UTF-8: Review Focus 3), `receipt_without_bundle_has_no_app_bundles`, `apple_receipts_flagged`, `any_failed_call_sets_ok_false` (Review Focus 1), `pkgutil_file_info_is_never_used`.
- [ ] **Step 2: Implement** via `CommandRunner` with a timeout; no disk cache (`// shortcut: re-read each session, add a cache if startup is slow`).
- [ ] **Step 3: Close-out.** Commit `feat: read pkgutil receipts`.

### Task 16: What an app's receipt adds on Uninstall (E1, D14)

**Files:** Modify `src/catalog/receipts.rs`, `src/catalog/appfiles.rs`, `src/catalog/apps.rs` (owner `pkg:<id>`), `src/catalog/appsdata.rs`, `src/catalog/apppolicy.rs` (allowed roots), `docs/features.md`, `docs/safety.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub struct ReceiptParts { strict: Vec<PathBuf>, other: Vec<PathBuf>, receipt_files: [PathBuf; 2], shared: usize }`; `pub fn parts_for_app(app: &AppBundle, ids: &BTreeSet<String>, set: &ReceiptSet, others: &[&Receipt]) -> Option<ReceiptParts>`. A receipt belongs to an app when its `--files` contains the app bundle at the path found, or it has the same id. Strict part: `/Library/LaunchAgents/<id>*.plist`, `/Library/LaunchDaemons/<id>*.plist`, `/Library/PrivilegedHelperTools/<id>*` at an id boundary (end, `.` or `-`), and the bundle. Other part, label "Other files this installer put down", `kept`, only in `/Applications` and `/Library/{Application Support, Preferences, PreferencePanes, Internet Plug-Ins, Caches, Frameworks}`, `/Library/Java/JavaVirtualMachines`. Last part "Installer receipt" (`.plist` + `.bom` of `/private/var/db/receipts/<id>`). A path another non-same-app receipt lists is skipped and counted as shared.

- [ ] **Step 1: Write failing tests** `strict_part_found_at_id_boundary`, `id_x_not_found` (`<id>x`), `receipt_id_not_starting_at_boundary_gives_no_strict_part`, `other_part_is_kept_and_warns_may_be_shared`, `fonts_and_shared_frameworks_not_offered`, `shared_vendor_path_skipped_and_counted`, `receipt_files_join_as_last_part`, `owner_shows_installed_by_package`, `hostile_receipt_paths_never_reach_allow_outside` (Review Focus 3), `bulk_mark_takes_strict_and_receipt_not_other`.
- [ ] **Step 2: Implement**; unlock outside-home paths through `Policy::allow_outside` only for what the rules produced.
- [ ] **Step 3: Close-out.** Commit `feat: an app's installer receipt adds its launch items and helpers`.

### Task 17: Stale receipts on Leftovers (E2, D10)

**Files:** Modify `src/catalog/receipts.rs`, `src/catalog/leftovers.rs`, `src/session/lists.rs`, `docs/features.md`, `docs/known-limits.md` (remove the receipts line, F8), `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub fn orphaned(set: &ReceiptSet, index: &InstalledIndex, home_apps: &[PathBuf]) -> Vec<&Receipt>`; `LeftoverGroup` kind `Receipt` whose reason is "receipt `<id>` installed `<bundle>` on `<date>`; the app is gone".

- [ ] **Step 1: Write failing tests** `orphan_needs_every_bundle_missing`, `app_moved_to_user_applications_is_not_orphan`, `index_has_bundle_id_or_file_name_means_not_orphan`, `receipt_without_bundle_never_judged`, `apple_and_other_volume_receipts_never_judged`, `receipt_only_group_is_listed` (D10), `surviving_paths_pass_protected_running_idle_checks`, `path_listed_by_live_receipt_never_a_leftover`, `failed_pkgutil_lists_nothing` (Review Focus 1), `mark_on_one_page_shows_on_the_other` (mark belongs to the path).
- [ ] **Step 2: Implement**; re-measure and put the real count in `docs/features.md` ("47 of 123 / 17 of 47" is the first estimate, path-only).
- [ ] **Step 3: Close-out.** Commit `feat: stale installer receipts as leftover evidence`.

### Task 18: `/usr/local` paths from a receipt (E4, D11)

**Files:** Modify `src/catalog/receipts.rs`, `src/catalog/apppolicy.rs`, `src/safety.rs` (`/usr/local` as an allowed root only for receipt-listed paths), `docs/safety.md`, `docs/features.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub fn usr_local_parts(r: &Receipt, others: &[&Receipt], brew: &BrewFacts) -> Vec<PathBuf>`; rules: (a) a file or symlink directly inside `/usr/local/{bin,sbin,etc,lib,include,share,opt,var}`, or (b) a folder directly inside one of those or directly under `/usr/local` that is not a standard name. Never `/usr/local` or a standard subfolder itself, never `Cellar`, `Caskroom`, `Homebrew`, `Frameworks`, a symlink into `Cellar`, or a path brew reports for an installed formula, or one another receipt or installed app lists.

- [ ] **Step 1: Write failing tests** `file_in_usr_local_bin_offered`, `mysql_folder_offered`, `standard_folder_never_offered`, `homebrew_paths_never_offered` (including a symlink into `Cellar`), `shared_path_skipped`, `symlink_escape_out_of_usr_local_refused` (Review Focus 3), `part_is_kept_with_warning_and_bulk_skips_it`, `root_owned_one_takes_the_same_validate`.
- [ ] **Step 2: Implement** as a separate part labelled "Installed outside the usual folders (`/usr/local`)".
- [ ] **Step 3: Close-out.** Commit `feat: /usr/local files an installer listed, kept by default`.

### Task 19: Receipt moves through the prompt, restorable (E, "to be proved")

**Files:** Modify `src/session/flow.rs`, `src/elevate.rs` (no new op: `mv` of two paths), `docs/development.md` (add to the manual list), `docs/known-limits.md`, `CHANGELOG.md`.

- [ ] **Step 1: Write failing tests** `receipt_pair_moves_as_one_group_of_two_mv_records`, `receipt_restore_uses_put`, `receipt_never_uses_pkgutil_forget`, `receipt_group_leaves_when_one_file_refused` (the group is reported failed as a whole, the other file is left where it was or restored; the filesystem decides).
- [ ] **Step 2: Implement.** Do not claim this works before the manual run.
- [ ] **Step 3: Manual (owner-run, a throwaway pkg install):** move the receipt out through the real prompt, then restore it; `pkgutil --pkgs` must agree both times. Write the result in `docs/development.md`.
- [ ] **Step 4: Close-out.** Commit `feat: installer receipts move through the password prompt and restore`.

## Phase 5: evidence from other tools (G)

### Task 20: Embedded ids for every exact-id location (G6)

**Files:** Modify `src/catalog/appfiles.rs`, `src/catalog/apps.rs`, `CHANGELOG.md`.

- [ ] **Step 1: Write failing tests** `containers_group_containers_application_scripts_use_nested_ids`, `xpc_and_extension_ids_count`, `no_substring_leak` (`<nested>x`).
- [ ] **Step 2: Implement:** check first which locations `parts_of` already feeds with nested ids; extend the rest.
- [ ] **Step 3: Close-out.** Commit `fix: helper and extension ids reach every exact-id location`.

### Task 21: Launch items by program path (G5)

**Files:** Modify `src/catalog/appfiles.rs`, `src/catalog/leftovers.rs` (share the plist reader), `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub fn launch_program(plist: &Path) -> Option<PathBuf>` (`Program`, else `ProgramArguments[0]`; read as data, never run).

- [ ] **Step 1: Write failing tests** `plist_whose_program_is_inside_bundle_belongs_to_app`, `program_outside_bundle_not_attached`, `program_through_symlink_resolved_with_canonicalize`, `library_daemon_gets_bootout_first`, `unreadable_plist_is_skipped` (Review Focus 1).
- [ ] **Step 2: Implement** for `~/Library/LaunchAgents`, `/Library/LaunchAgents`, `/Library/LaunchDaemons`.
- [ ] **Step 3: Close-out.** Commit `feat: launch items found by the program they run`.

### Task 22: Native-messaging manifests (G4)

**Files:** Modify `src/catalog/appfiles.rs`, `CHANGELOG.md`.

- [ ] **Step 1: Write failing tests** `manifest_path_inside_bundle_found`, `path_outside_not_found`, `symlinked_manifest_refused`, `over_64_kib_refused`, `invalid_json_skipped`, `firefox_under_mozilla_and_library_both_read`.
- [ ] **Step 2: Implement** with `serde_json`; roots: Chrome, Chromium, Edge, Brave `NativeMessagingHosts` and Firefox under `Mozilla/`, home and `/Library`; the manifest's `path` is `canonicalize`d.
- [ ] **Step 3: Close-out.** Commit `feat: browser native-messaging manifests of an app`.

### Task 23: Channel words (G8)

**Files:** Modify `src/catalog/appfiles.rs`, `CHANGELOG.md`.

- [ ] **Step 1: Write failing tests** `id_dot_stable_in_application_support_and_caches_found`, `id_dot_stablex_not_found`, `unknown_channel_word_not_found`, `other_places_not_widened`.
- [ ] **Step 2: Implement** the closed list.
- [ ] **Step 3: Close-out.** Commit `feat: channel-suffixed app folders`.

### Task 24: Sibling guard (G2)

**Files:** Modify `src/catalog/appfiles.rs` (`parts_of`'s `siblings`), `src/catalog/appmgr.rs`, `src/bridge/` details text, `CHANGELOG.md`.

- [ ] **Step 1: Write failing tests** `two_bundles_one_id_each_plan_is_bundle_plus_own_contents`, `no_id_folders_no_launcher_payload_no_crash_reports_no_receipt_parts_for_sibling`, `details_say_another_install_shares_this_id`, `cask_with_shared_id_is_plain_brew_uninstall`, `vendor_shared_test_is_separate_from_same_id_guard`.
- [ ] **Step 2: Implement** the guard before every other rule.
- [ ] **Step 3: Close-out.** Commit `feat: apps that share one id only remove their own bundle`.

### Task 25: Steam shortcut label (G9)

**Files:** Modify `src/catalog/appfiles.rs` (next to the launcher-payload reader), `CHANGELOG.md`.

- [ ] **Step 1: Write failing tests** `launcher_with_steam_run_url_labelled`, `size_is_the_shortcuts_own`, `steam_folders_never_offered`, `other_script_unchanged`.
- [ ] **Step 2: Implement** by reading the script as text (cap 1 MiB).
- [ ] **Step 3: Close-out.** Commit `feat: label Steam shortcuts`.

### Task 26: Receipts feed the installed index (G1)

**Files:** Modify `src/catalog/apps.rs` (`InstalledIndex`), `src/catalog/appsdata.rs`, `src/catalog/receipts.rs`, `CHANGELOG.md`.

- [ ] **Step 1: Write failing tests** `app_outside_scan_roots_added_from_receipt`, `id_read_from_the_bundles_own_info_plist`, `receipt_for_missing_bundle_adds_nothing`, `apple_receipts_skipped`, `task_17_orphan_test_uses_the_same_data`, `failed_pkgutil_leaves_index_unchanged`.
- [ ] **Step 2: Implement** on the same discovery pass as Task 15's read (one `pkgutil` run).
- [ ] **Step 3: Close-out.** Commit `feat: receipts add installed apps to the index`.

### Task 27: Entitlement-attributed group containers (G3)

**Files:** Create `src/catalog/entitlements.rs`; modify `Cargo.toml` and `Cargo.lock` through `cargo add`, `src/catalog/appfiles.rs`, `CLAUDE.md`, `docs/development.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub fn app_groups(bundle: &Path, runner: &dyn CommandRunner) -> Option<Vec<String>>` (`None` = unreadable, then the old "strip team id" rule runs). Uninstall only; Leftovers keeps the name rule.

- [ ] **Step 1: Spike with a decision gate (before any test).** Read the crate's current docs with Context7 (`/kornelski/rust-security-framework`) again at the start of this task. Checked 2026-12-21: version 3.7.0 offers `os::macos::code_signing::{SecStaticCode::from_path, check_validity, path}` and `SecRequirement`; it has **no** call that returns signing information or entitlements, and neither does `security-framework-sys` 2.17.0. So the in-process route means `cargo add security-framework core-foundation`, `SecStaticCode::from_path`, plus our own small `extern "C"` declaration of `SecCodeCopySigningInformation` and the `kSecCodeInfoEntitlementsDict` key, in one `unsafe` block, on the discovery thread. Find out in the spike which `SecCSFlags` value makes the entitlements dictionary appear. Try five real apps: a sandboxed app, a hardened non-sandboxed one, an ad-hoc signed one, an unsigned one, and one whose bundle is damaged. **Gate:** if all five give a correct answer or a clean `None` with no crash or hang, keep the in-process route. If not, switch to the owner's fallback: `codesign -d --entitlements :- <bundle>` through `CommandRunner`, parsed as a plist. Write the outcome in `docs/development.md` before continuing.
- [ ] **Step 2: Write failing tests** (they must not depend on the route): `name_in_entitlement_list_attached`, `name_not_in_list_not_attached`, `unsigned_app_returns_none_and_falls_back_to_name_rule`, `entitlement_replaces_strip_team_id_when_readable`, `unreadable_or_timeout_is_none` (Review Focus 1). The extractor takes the parsed entitlement dictionary, so tests feed plain data; the FFI call and the `codesign` call are each one thin function checked by the manual list.
- [ ] **Step 3: Implement** `app_groups` and wire it into `parts_of` for Uninstall.
- [ ] **Step 4: Close-out.** Commit `feat: group containers named by the app's entitlements`.

### Task 28: Evidence tiers (G11)

**Files:** Modify `src/catalog/appfiles.rs` (`AppPart`: replace `kept: bool` by `tier: Tier`, with `kept()` = tier is not Certain), `src/session/marks.rs`, `src/session/lists.rs` (`TRow`), `src/bridge/lists.rs`, `src/front/list.rs`, `docs/features.md`, `docs/safety.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub enum Tier { Certain, Likely, ByName }`. Certain: exact id, receipt strict part, launch item by program path, entitlement. Likely: container metadata, known-apps table, a receipt's other part, `/usr/local` part. ByName: G7.

- [ ] **Step 1: Write failing tests** `bulk_mark_takes_certain_only`, `likely_and_by_name_markable_one_by_one`, `tier_word_drawn_in_both_front_ends` (bridge snapshot carries the word; no front-end rule), `earlier_kept_parts_map_to_likely` (Tasks 14, 16, 18).
- [ ] **Step 2: Implement** and retrofit.
- [ ] **Step 3: Close-out.** Commit `feat: evidence tiers, bulk marks take Certain only`.

### Task 29: Guarded name variants, Uninstall only (G7)

**Files:** Modify `src/catalog/appfiles.rs`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub fn name_variants(info: &BundleNames) -> BTreeSet<String>` from `CFBundleName`, `CFBundleDisplayName`, file name without `.app`; each also with spaces removed, `-`, `_`; trailing version removed only when `CFBundleName` itself lacks it.

- [ ] **Step 1: Write failing tests** `foo_bar_gives_foobar_foo_dash_bar_foo_underscore_bar`, `alfred_4_gives_alfred_only_when_name_lacks_version`, `refuses_library_data_cache_shared_common_support_resources`, `refuses_under_5_characters`, `never_a_substring`, `only_four_places` (`Application Support`, `Caches`, `Logs`, `Saved Application State`), `no_dot_folders`, `match_is_tier_by_name_and_says_matched_by_name`, `leftovers_page_does_not_use_variants`, `case_insensitive_match_yields_one_part` (Review Focus 4).
- [ ] **Step 2: Implement.**
- [ ] **Step 3: Close-out.** Commit `feat: guarded name variants on the Uninstall page`.

### Task 30: Orphan-service protections (G15)

**Files:** Modify `src/catalog/sdkids.rs`, `src/catalog/leftovers.rs`, `docs/features.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub const PROTECTED_VENDOR_PREFIXES: &[&str]` (MDM, endpoint-security, VPN, antivirus ids; the implementer proposes the list in the PR, the owner approves it); `pub fn vendor_protected(id: &str) -> bool`.

- [ ] **Step 1: Write failing tests** `protected_vendor_item_listed_dimmed_with_vendor_uninstaller_reason`, `sh_brew_and_homebrew_mxcl_never_listed`, `program_on_unmounted_volume_not_listed`, `program_inside_bundle_spotlight_timed_out_assumed_to_exist` (Review Focus 1), `personal_certificate_helper_without_parent_never_orphan`.
- [ ] **Step 2: Implement.**
- [ ] **Step 3: Close-out.** Commit `feat: launch items of protected vendors and Homebrew are never orphans`.

### Task 31: Container stubs (G16)

**Files:** Modify `src/catalog/leftovers.rs`, `CHANGELOG.md`.

- [ ] **Step 1: Write failing tests** `container_with_only_metadata_plist_offered_size_zero`, `any_other_entry_makes_it_a_normal_container`, `removed_by_moving_the_folder` (no special op).
- [ ] **Step 2: Implement.**
- [ ] **Step 3: Close-out.** Commit `feat: empty container stubs as leftovers`.

### Task 32: Config-reference hint (G10)

**Files:** Create `src/catalog/confighint.rs`; modify `src/catalog/mod.rs`, `src/bridge/dialogs.rs`, `src/front/dialogs.rs` (finish dialog line), `docs/features.md`, `CHANGELOG.md`.

**Interfaces:**
- Produces: `pub fn mentions(home: &Path, removed: &[PathBuf]) -> Vec<(PathBuf, PathBuf)>` (file, removed path). Constant file list: `.zshrc`, `.zprofile`, `.bash_profile`, `.config/fish/config.fish`, `.gitconfig`, plus a constant list of tool configs.

- [ ] **Step 1: Write failing tests** `mention_found_prints_file_and_path_only`, `contents_never_in_output`, `file_over_1_mib_skipped`, `non_utf8_file_skipped`, `never_edits` (mtime and bytes unchanged), `symlinked_config_read_but_not_followed_outside_home`.
- [ ] **Step 2: Implement.**
- [ ] **Step 3: Close-out.** Commit `feat: say which config files still mention a removed app`.

### Task 33: Leftovers right after a removal (G12)

**Files:** Modify `src/session/flow.rs`, `src/session/lists.rs`, `src/bridge/dialogs.rs`, `src/front/dialogs.rs`, `src/front/keys.rs` (one key to open the page), `docs/keys.md`, `docs/features.md`, `CHANGELOG.md`.

- [ ] **Step 1: Write failing tests** `finished_review_with_app_bundle_starts_one_lookup_for_that_id`, `not_a_full_rebuild`, `finish_line_counts_things_still_on_disk`, `no_line_when_nothing_left`, `lookup_uses_index_without_the_removed_id` (Task 12), `key_opens_leftovers_page` (digits stay the sidebar position: `PAGES`).
- [ ] **Step 2: Implement.**
- [ ] **Step 3: Close-out.** Commit `feat: offer the leftovers of an app right after removing it`.

### Task 34: After-removal polish (G13)

**Files:** Modify `src/session/flow.rs`, `src/catalog/command.rs` (commands), `src/bridge/dialogs.rs`, `docs/safety.md`, `docs/features.md`, `CHANGELOG.md`.

- [ ] **Step 1: Write failing tests** with `FakeRunner`: `lsregister_unregister_runs_as_user_per_removed_bundle`, `dock_tile_removed_only_when_file_data_points_at_removed_path`, `killall_dock_once_at_end_and_only_if_changed`, `killall_dock_is_listed_in_the_review_commands`, `restart_needed_line_for_daemon_kext_system_extension`, `each_failure_is_one_line_and_never_blocks`.
- [ ] **Step 2: Implement.** The `defaults` edit reads the `persistent-apps` plist, changes a tile only for the removed path, and never touches another tile.
- [ ] **Step 3: Close-out.** Commit `feat: unregister removed apps and clean their Dock tile`.

### Task 35: Helper collapsing and versions (G17)

**Files:** Modify `src/front/list.rs`, `src/bridge/lists.rs`, `docs/features.md`, `CHANGELOG.md`. Display only, no evidence.

- [ ] **Step 1: Write failing tests** `helper_apps_fold_into_parent_row`, `copies_of_one_app_group_under_one_header_with_versions`, `marks_and_sizes_unchanged_by_folding`, `terminal_and_window_agree` (same bridge data).
- [ ] **Step 2: Implement.**
- [ ] **Step 3: Close-out.** Commit `feat: fold helper apps and group copies in the list`.

### Task 36: G14 (deferred, blocked on milestone 9; no work here)

G14 (Homebrew cask `zap` paths as ordinary rows) needs the rule catalog (`data/catalog/casks.jsonl`, `catalog/rules.rs`), which exists only after milestone 9, step 1 and its reader. Until then a Homebrew-managed app keeps today's behaviour. When milestone 9's reader is built, G14 is revisited there ("Work that comes back to milestone 8"). **Do not build it in this plan.**

## Phase 6: wrap-up

### Task 37: Documents sweep, full gate, whole-branch review

**Files:** `CLAUDE.md` (the "Never ask for a password" paragraph, `elevate.rs`, code map for `catalog/receipts.rs`, `knownapps.rs`, `sdkids.rs`, `entitlements.rs`, `confighint.rs`), `README.md`, `docs/features.md`, `docs/safety.md`, `docs/known-limits.md` (F1 to F3, F5, F6, F8 removed; what remains added: a vendor folder shared by several apps is in each total, sizes outside home are plain allocated bytes, a restored tree gets the top level's owner), `docs/development.md`, the milestone 6 design (pointer here), the design doc status line (built).

- [ ] **Step 1: Check each document against the code** by grepping for each new name; fix drift.
- [ ] **Step 2: Run** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo build && python3 -I scripts/smoke_pty.py target/debug/maccleanup`; all pass.
- [ ] **Step 3: Whole-branch review** (the second one is owed per `docs/known-limits.md`): `/code-review high` on the branch; fix real findings as their own commits.
- [ ] **Step 4: Commit** `docs: milestone 8 documents`.

---

## Self-review

- **Spec coverage:** A1 to A4 (Tasks 1 to 6), B (7 to 9), C (10), D (14), E1 to E4 (15 to 19), F1 to F3 (2, 3, 5), F4 (11), F5 (12), F6 (13), F7 (6, 19, 27 manual), F8 (17), G1 to G13 and G15 to G17 (26, 21, 22, 23, 24, 25, 27, 28, 29, 20, 30, 31, 32, 33, 34, 35), G14 deferred (36). Order follows the design's "Order of work", except that G is listed in the design's order (G6, G5, G4, G8, G2, G9, G1, G3, G11, G7, G15, G16, G10, G12, G13, G17).
- **Types:** `AppPart.kept` (Task 14) becomes `Tier` (Task 28); `ElevatedMove.key` (Task 1) feeds `ElevatedOp::Mv` (Task 2); `Put` carries `uid`/`gid` from Task 2 on, so Task 5 only validates and uses them.
- **Known soft spot:** Task 1 says `Elevator::move_all` keeps its return type; Task 2 adds `run_batch`. If that turns out awkward once the code is open, change both tasks together, not one.
