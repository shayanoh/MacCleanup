/// How a confirmed deletion proceeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteMode {
    /// Move to the ToBeDeleted folder only.
    SoftOnly,
    /// Move, then permanently empty what was just moved.
    SoftThenEmpty,
    /// Permanently delete items already in ToBeDeleted.
    EmptyHeld,
}

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use crate::catalog::{CommandRunner, CommandSpec, RunControl};
use crate::elevate::{ElevatedMove, ElevatedOp, Elevator, NoElevator, bootout_op, identity_key};
use crate::safety::Policy;
use crate::softdelete::{DeleteCounters, HeldItem, HoldError, Holding};
use crate::usage::Usage;

/// Which part of a delete is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Moving items into ToBeDeleted (instant renames).
    Moving,
    /// Permanently deleting files.
    Deleting,
    /// Running tools' own cleanup commands.
    Command,
}

#[derive(Clone, Debug)]
pub enum DeleteEvent {
    /// Progress so far. `usage` is how much has been processed and `of` the
    /// expected grand total (a move and a delete each count once), so
    /// `usage / of` is the fraction done. `done` / `total` count items.
    Progress {
        done: usize,
        total: usize,
        usage: Usage,
        of: Usage,
        phase: Phase,
        current: PathBuf,
    },
    Failed {
        path: PathBuf,
        error: String,
    },
    Finished {
        moved: Usage,
        emptied: Usage,
        failures: usize,
    },
}

/// A MacPorts `uninstall` that runs in the password batch, after the moves;
/// the job checks `bundle` is gone afterwards, whatever the batch reported.
#[derive(Clone, Debug)]
pub struct PortRun {
    pub op: ElevatedOp,
    pub bundle: PathBuf,
}

/// A delete running on its own thread; the UI polls it without blocking.
/// Asked on the job thread just before the moves, with every path of the
/// job: the ones that are in use right now, with why (`in use by Safari`).
pub type InUse = Arc<dyn Fn(&[PathBuf]) -> Vec<(PathBuf, String)> + Send + Sync>;

pub struct DeleteJob {
    rx: mpsc::Receiver<DeleteEvent>,
    thread: thread::JoinHandle<()>,
}

impl DeleteJob {
    /// Move items to ToBeDeleted, then (for `SoftThenEmpty`) delete them for good.
    pub fn start(
        holding: Arc<Holding>,
        policy: Arc<Policy>,
        items: Vec<(PathBuf, Usage)>,
        mode: DeleteMode,
    ) -> DeleteJob {
        DeleteJob::start_with(holding, policy, items, mode, Arc::new(NoElevator))
    }

    /// Like [`start`](Self::start); items outside the home folder that a normal
    /// move is not allowed to touch go to `elevator` as one batch.
    pub fn start_with(
        holding: Arc<Holding>,
        policy: Arc<Policy>,
        items: Vec<(PathBuf, Usage)>,
        mode: DeleteMode,
        elevator: Arc<dyn Elevator>,
    ) -> DeleteJob {
        DeleteJob::start_guarded(
            holding,
            policy,
            items,
            mode,
            elevator,
            Arc::new(|_| Vec::new()),
            Vec::new(),
        )
    }

    /// Like [`start_with`](Self::start_with); an item `in_use` reports is
    /// left where it was and reported as failed (a program opened it after
    /// the list was read).
    pub fn start_guarded(
        holding: Arc<Holding>,
        policy: Arc<Policy>,
        items: Vec<(PathBuf, Usage)>,
        mode: DeleteMode,
        elevator: Arc<dyn Elevator>,
        in_use: InUse,
        runs: Vec<PortRun>,
    ) -> DeleteJob {
        DeleteJob::start_checked(
            holding,
            policy,
            items,
            mode,
            elevator,
            in_use,
            runs,
            HashMap::new(),
        )
    }

    /// Like [`start_guarded`](Self::start_guarded); `expected` holds the
    /// identity key ([`identity_key`]) each item had when the review listed
    /// it. An item that is a different object now (a folder swapped for a
    /// link) is left alone and reported as changed since the review.
    #[allow(clippy::too_many_arguments)]
    pub fn start_checked(
        holding: Arc<Holding>,
        policy: Arc<Policy>,
        items: Vec<(PathBuf, Usage)>,
        mode: DeleteMode,
        elevator: Arc<dyn Elevator>,
        in_use: InUse,
        runs: Vec<PortRun>,
        expected: HashMap<PathBuf, String>,
    ) -> DeleteJob {
        let (tx, rx) = mpsc::channel();
        let thread = thread::spawn(move || {
            run_move(
                &holding,
                &policy,
                items,
                mode,
                elevator.as_ref(),
                Extras {
                    in_use: &in_use,
                    runs: &runs,
                    expected: &expected,
                },
                &tx,
            )
        });
        DeleteJob { rx, thread }
    }

    /// Permanently delete items that are already in ToBeDeleted.
    pub fn empty_held(holding: Arc<Holding>, items: Vec<HeldItem>) -> DeleteJob {
        let (tx, rx) = mpsc::channel();
        let thread = thread::spawn(move || run_empty(&holding, items, &tx));
        DeleteJob { rx, thread }
    }

    /// Everything that happened since the last poll (never blocks).
    pub fn poll(&self) -> Vec<DeleteEvent> {
        self.rx.try_iter().collect()
    }

    /// Has the job's thread ended? After it has, one more `poll` returns all
    /// it will ever report (a thread that panicked reports no `Finished`).
    pub fn thread_ended(&self) -> bool {
        self.thread.is_finished()
    }
}

/// Where a running delete stands, for progress events.
struct Tally<'a> {
    tx: &'a mpsc::Sender<DeleteEvent>,
    total: usize,
    of: Usage,
}

impl Tally<'_> {
    fn progress(&self, done: usize, usage: Usage, phase: Phase, current: &Path) {
        let _ = self.tx.send(DeleteEvent::Progress {
            done,
            total: self.total,
            usage,
            of: self.of,
            phase,
            current: current.to_path_buf(),
        });
    }

    /// Delete one held item for good on a helper thread while this thread
    /// reports the helper's live counters, so a single huge folder still
    /// shows steady progress.
    fn delete_forever(
        &self,
        holding: &Holding,
        id: &str,
        base: Usage,
        done: usize,
        current: &Path,
    ) -> Result<Usage, HoldError> {
        let counters = DeleteCounters::default();
        thread::scope(|scope| {
            let worker = scope.spawn(|| holding.delete_forever_with(id, &counters));
            while !worker.is_finished() {
                thread::sleep(Duration::from_millis(40));
                self.progress(done, base + counters.usage(), Phase::Deleting, current);
            }
            worker
                .join()
                .unwrap_or_else(|_| Err(HoldError::Io(io::Error::other("delete thread panicked"))))
        })
    }
}

/// What a move job asks besides its items.
struct Extras<'a> {
    in_use: &'a InUse,
    runs: &'a [PortRun],
    expected: &'a HashMap<PathBuf, String>,
}

/// The moved receipt files whose other half did not move.
fn half_receipts(held: &[(String, PathBuf)]) -> Vec<PathBuf> {
    held.iter()
        .filter_map(|(_, path)| {
            let id = crate::catalog::apppolicy::receipt_file_id(path)?;
            let other = if path.extension().is_some_and(|e| e == "plist") {
                "bom"
            } else {
                "plist"
            };
            let sibling = path.with_file_name(format!("{id}.{other}"));
            (!held.iter().any(|(_, p)| *p == sibling)).then(|| path.clone())
        })
        .collect()
}

/// Takes the halves of receipts out of `held` and returns them.
fn take_half_receipts(held: &mut Vec<(String, PathBuf)>) -> Vec<PathBuf> {
    let halves = half_receipts(held);
    held.retain(|(_, p)| !halves.contains(p));
    halves
}

fn run_move(
    holding: &Holding,
    policy: &Policy,
    items: Vec<(PathBuf, Usage)>,
    mode: DeleteMode,
    elevator: &dyn Elevator,
    extras: Extras<'_>,
    tx: &mpsc::Sender<DeleteEvent>,
) {
    let Extras {
        in_use,
        runs,
        expected,
    } = extras;
    let phases = if mode == DeleteMode::SoftThenEmpty {
        2
    } else {
        1
    };
    let items_total: Usage = items.iter().map(|(_, u)| *u).sum();
    let tally = Tally {
        tx,
        total: items.len() * phases + runs.len(),
        of: (0..phases).fold(Usage::default(), |acc, _| acc + items_total),
    };
    let (mut done, mut failures) = (0usize, 0usize);
    let (mut moved, mut emptied) = (Usage::default(), Usage::default());
    let mut held: Vec<(String, PathBuf)> = Vec::new();

    // Items outside home that a normal move may not touch: one batch later.
    let mut denied: Vec<(PathBuf, Usage)> = Vec::new();
    let busy = in_use(&items.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>());
    for (path, usage) in items {
        if let Some((_, why)) = busy.iter().find(|(p, _)| *p == path) {
            failures += 1;
            let _ = tx.send(DeleteEvent::Failed {
                path: path.clone(),
                error: format!("{why}: left where it was"),
            });
            done += 1;
            tally.progress(done, moved, Phase::Moving, &path);
            continue;
        }
        // The object the review listed must still be the one at this path.
        if let Some(key) = expected.get(&path)
            && identity_key(&path).is_ok_and(|now| now != *key)
        {
            failures += 1;
            let _ = tx.send(DeleteEvent::Failed {
                path: path.clone(),
                error: "changed since the review, look again".to_string(),
            });
            done += 1;
            tally.progress(done, moved, Phase::Moving, &path);
            continue;
        }
        elevator.stop_agent(&path);
        match holding.move_in(policy, &path, usage) {
            Ok(item) => {
                moved += usage;
                held.push((item.id, path.clone()));
            }
            Err(HoldError::Io(e))
                if e.kind() == io::ErrorKind::PermissionDenied
                    && !path.starts_with(policy.home())
                    && !policy.is_temp_entry(&path) =>
            {
                denied.push((path, usage));
                continue;
            }
            Err(e) => {
                failures += 1;
                let _ = tx.send(DeleteEvent::Failed {
                    path: path.clone(),
                    error: e.to_string(),
                });
            }
        }
        done += 1;
        tally.progress(done, moved, Phase::Moving, &path);
    }

    if !denied.is_empty() || !runs.is_empty() {
        let mut slots = Vec::new();
        for (path, usage) in denied {
            // Which object the review listed, read before anything else
            // happens; the script refuses a different one.
            let booked =
                identity_key(&path).map_err(|e| HoldError::Io(io::Error::other(e.to_string())));
            match booked.and_then(|key| holding.reserve(policy, &path, usage).map(|r| (key, r))) {
                Ok((key, r)) => slots.push((path, usage, r, key)),
                Err(e) => {
                    failures += 1;
                    done += 1;
                    let _ = tx.send(DeleteEvent::Failed {
                        path: path.clone(),
                        error: e.to_string(),
                    });
                    tally.progress(done, moved, Phase::Moving, &path);
                }
            }
        }
        // A launch daemon is stopped first, in the same batch.
        let daemons = elevator.daemons_dir();
        let mut ops: Vec<ElevatedOp> = Vec::new();
        let mut stopped: Vec<PathBuf> = Vec::new();
        for (p, _, r, key) in &slots {
            if let Some(op) = bootout_op(p, &daemons) {
                ops.push(op);
                stopped.push(p.clone());
            }
            ops.push(ElevatedOp::Mv(ElevatedMove {
                from: p.clone(),
                to: r.payload.clone(),
                key: key.clone(),
            }));
        }
        ops.extend(runs.iter().map(|r| r.op.clone()));
        let result = if ops.is_empty() {
            Ok(())
        } else {
            elevator.run_batch(&ops)
        };
        for (path, usage, r, key) in slots {
            // Trust the filesystem, not the report (a batch can fail after
            // some items moved): what matters is that the payload is in its
            // slot. The original may be back by now (an updater): that must
            // never turn a moved item into an untracked payload.
            let landed = std::fs::symlink_metadata(&r.payload).is_ok();
            if landed {
                // A failure to note it only costs a plainer restore later.
                let _ = holding.mark_elevated(&r.item.id);
                moved += usage;
                held.push((r.item.id.clone(), path.clone()));
            } else {
                holding.unreserve(&r);
                failures += 1;
                let swapped = identity_key(&path).is_ok_and(|now| now != key);
                let error = match &result {
                    _ if swapped => "changed since the review, look again".to_string(),
                    _ if stopped.contains(&path) && result.is_ok() => {
                        "still running after launchctl bootout: left where it was".to_string()
                    }
                    Err(e) => e.to_string(),
                    Ok(()) => "the item is still where it was".to_string(),
                };
                let _ = tx.send(DeleteEvent::Failed {
                    path: path.clone(),
                    error,
                });
            }
            done += 1;
            tally.progress(done, moved, Phase::Moving, &path);
        }
        // The filesystem decides whether a MacPorts removal worked.
        for r in runs {
            if std::fs::symlink_metadata(&r.bundle).is_ok() {
                failures += 1;
                let error = match &result {
                    Err(e) => e.to_string(),
                    Ok(()) => "port uninstall did not remove it".to_string(),
                };
                let _ = tx.send(DeleteEvent::Failed {
                    path: r.bundle.clone(),
                    error,
                });
            }
            done += 1;
            tally.progress(done, moved, Phase::Moving, &r.bundle);
        }
    }

    // A receipt is two files: when only one of them landed, `pkgutil` would
    // find a broken receipt. Say so, and keep that file in To Be Deleted even
    // when everything else is emptied (restoring it puts the pair back).
    for path in take_half_receipts(&mut held) {
        failures += 1;
        let _ = tx.send(DeleteEvent::Failed {
            path,
            error: "only one of the receipt's two files moved: restore it from To Be Deleted"
                .to_string(),
        });
    }

    if mode == DeleteMode::SoftThenEmpty {
        for (id, path) in held {
            match tally.delete_forever(holding, &id, moved + emptied, done, &path) {
                Ok(usage) => emptied += usage,
                Err(e) => {
                    failures += 1;
                    let _ = tx.send(DeleteEvent::Failed {
                        path: path.clone(),
                        error: e.to_string(),
                    });
                }
            }
            done += 1;
            tally.progress(done, moved + emptied, Phase::Deleting, &path);
        }
    }

    let _ = tx.send(DeleteEvent::Finished {
        moved,
        emptied,
        failures,
    });
}

fn run_empty(holding: &Holding, items: Vec<HeldItem>, tx: &mpsc::Sender<DeleteEvent>) {
    let tally = Tally {
        tx,
        total: items.len(),
        of: items.iter().map(HeldItem::usage).sum(),
    };
    let (mut done, mut failures) = (0usize, 0usize);
    let mut emptied = Usage::default();
    for item in items {
        let shown = PathBuf::from(&item.held_name);
        match tally.delete_forever(holding, &item.id, emptied, done, &shown) {
            Ok(usage) => emptied += usage,
            Err(e) => {
                failures += 1;
                let _ = tx.send(DeleteEvent::Failed {
                    path: item.original.clone(),
                    error: e.to_string(),
                });
            }
        }
        done += 1;
        tally.progress(done, emptied, Phase::Deleting, &shown);
    }
    let _ = tx.send(DeleteEvent::Finished {
        moved: Usage::default(),
        emptied,
        failures,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safety::Policy;
    use crate::softdelete::HeldItem;
    use crate::usage::Usage;
    use std::fs;
    use std::path::Path;
    use std::time::{Duration, Instant};

    struct Sandbox {
        _dir: tempfile::TempDir,
        home: PathBuf,
        holding: Arc<Holding>,
        policy: Arc<Policy>,
    }

    fn sandbox() -> Sandbox {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let home = base.join("home");
        fs::create_dir_all(&home).unwrap();
        let hold = base.join("hold");
        Sandbox {
            _dir: dir,
            home: home.clone(),
            holding: Arc::new(Holding::open(hold.clone()).unwrap()),
            policy: Arc::new(Policy::new(&home, &hold)),
        }
    }

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![b'x'; bytes]).unwrap();
    }

    fn run_to_end(job: &DeleteJob) -> Vec<DeleteEvent> {
        let start = Instant::now();
        let mut all = Vec::new();
        loop {
            all.extend(job.poll());
            if all
                .iter()
                .any(|e| matches!(e, DeleteEvent::Finished { .. }))
            {
                return all;
            }
            assert!(start.elapsed() < Duration::from_secs(120), "job timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn two_files(s: &Sandbox) -> Vec<(PathBuf, Usage)> {
        write(&s.home.join("p/a"), 100);
        write(&s.home.join("p/b"), 200);
        vec![
            (s.home.join("p/a"), Usage::new(100, 4096)),
            (s.home.join("p/b"), Usage::new(200, 4096)),
        ]
    }

    use crate::elevate::{ElevateError, FakeElevator};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_receipt_with_only_one_moved_file_is_reported() {
        let dir = std::path::Path::new(crate::catalog::apppolicy::RECEIPTS_DIR);
        let id = |s: &str| s.to_string();
        let plist = dir.join("dev.x.pkg.plist");
        let bom = dir.join("dev.x.pkg.bom");
        let other = dir.join("dev.y.pkg.plist");
        assert!(half_receipts(&[(id("1"), plist.clone()), (id("2"), bom.clone())]).is_empty());
        let lone = half_receipts(&[(id("1"), plist.clone())]);
        assert_eq!(lone.len(), 1);
        assert_eq!(lone[0], plist);
        assert_eq!(
            half_receipts(&[(id("1"), plist), (id("2"), bom), (id("3"), other.clone())]),
            [other]
        );
        // Anything that is not a receipt file is never a "half".
        assert!(half_receipts(&[(id("1"), PathBuf::from("/Applications/X.app"))]).is_empty());
    }

    #[test]
    fn a_lone_receipt_half_is_not_emptied_with_the_rest() {
        let dir = std::path::Path::new(crate::catalog::apppolicy::RECEIPTS_DIR);
        let lone = dir.join("dev.x.pkg.plist");
        let other = PathBuf::from("/Applications/X.app");
        let mut held = vec![
            ("1".to_string(), lone.clone()),
            ("2".to_string(), other.clone()),
        ];
        assert_eq!(take_half_receipts(&mut held), [lone]);
        assert_eq!(
            held,
            [("2".to_string(), other)],
            "only the half stays behind"
        );
    }

    /// The owner's test 4: the folder the review listed was swapped for a
    /// link between the review and the `y`.
    #[test]
    fn an_item_swapped_for_a_link_after_the_review_is_left_alone() {
        let s = sandbox();
        let items = two_files(&s);
        let (a, b) = (items[0].0.clone(), items[1].0.clone());
        let expected: HashMap<PathBuf, String> = items
            .iter()
            .map(|(p, _)| (p.clone(), identity_key(p).unwrap()))
            .collect();
        // `a` becomes a link to somewhere else; `b` is untouched.
        let real = s.home.join("p/a.real");
        std::fs::rename(&a, &real).unwrap();
        std::os::unix::fs::symlink(&real, &a).unwrap();
        let job = DeleteJob::start_checked(
            s.holding.clone(),
            s.policy.clone(),
            items,
            DeleteMode::SoftOnly,
            Arc::new(crate::elevate::NoElevator),
            Arc::new(|_| Vec::new()),
            Vec::new(),
            expected,
        );
        let events = run_to_end(&job);
        assert!(
            a.is_symlink() && real.exists(),
            "the link and its target stay"
        );
        assert!(!b.exists(), "the unchanged item moved");
        assert!(
            events.iter().any(|e| matches!(
                e,
                DeleteEvent::Failed { path, error }
                    if *path == a && error.contains("changed since the review")
            )),
            "{events:?}"
        );
    }

    /// Two files in a folder we cannot write to, outside home but counted as
    /// an app location by the policy. Skipped as root.
    type LockedPair = (Arc<Policy>, Vec<(PathBuf, Usage)>);

    fn locked_pair(s: &Sandbox) -> Option<LockedPair> {
        if unsafe { libc::geteuid() } == 0 {
            return None;
        }
        let outside = s.home.parent().unwrap().join("outside");
        write(&outside.join("locked/a"), 10);
        write(&outside.join("locked/b"), 10);
        fs::set_permissions(outside.join("locked"), fs::Permissions::from_mode(0o555)).unwrap();
        let policy = Arc::new(
            Policy::new(&s.home, s.home.parent().unwrap().join("hold").as_path())
                .with_extra_root(&outside),
        );
        let items = vec![
            (outside.join("locked/a"), Usage::new(10, 4096)),
            (outside.join("locked/b"), Usage::new(10, 4096)),
        ];
        Some((policy, items))
    }

    #[test]
    fn a_listed_temp_entry_never_goes_to_the_elevator() {
        let s = sandbox();
        // Two files in a folder we cannot write, offered by the Temporary
        // files list instead of as an app location.
        if locked_pair(&s).is_none() {
            return;
        }
        let outside = s.home.parent().unwrap().join("outside");
        let policy = Arc::new(Policy::new(
            &s.home,
            s.home.parent().unwrap().join("hold").as_path(),
        ));
        policy.allow_temp(vec![outside.join("locked/a"), outside.join("locked/b")]);
        let items = vec![
            (outside.join("locked/a"), Usage::new(10, 4096)),
            (outside.join("locked/b"), Usage::new(10, 4096)),
        ];
        let elevator = Arc::new(FakeElevator::moving());
        let job = DeleteJob::start_with(
            s.holding.clone(),
            policy,
            items,
            DeleteMode::SoftOnly,
            elevator.clone(),
        );
        let (_, _, failures) = finished(&run_to_end(&job));
        unlock(&s);
        assert_eq!(failures, 2, "refused, not moved");
        assert!(
            elevator.batches.lock().unwrap().is_empty(),
            "no password prompt for a temporary entry"
        );
    }

    fn unlock(s: &Sandbox) {
        let dir = s.home.parent().unwrap().join("outside/locked");
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o755));
    }

    #[test]
    fn permission_denied_items_go_to_one_elevated_batch() {
        let s = sandbox();
        let Some((policy, items)) = locked_pair(&s) else {
            return;
        };
        let elevator = Arc::new(FakeElevator::moving());
        let job = DeleteJob::start_with(
            s.holding.clone(),
            policy,
            items.clone(),
            DeleteMode::SoftOnly,
            elevator.clone(),
        );
        let (moved, _, failures) = finished(&run_to_end(&job));
        unlock(&s);
        assert_eq!(failures, 0);
        assert_eq!(moved.size, 20);
        let batches = elevator.batches.lock().unwrap();
        assert_eq!(batches.len(), 1, "one prompt for all");
        assert_eq!(batches[0].len(), 2);
        assert_eq!(s.holding.list().unwrap().len(), 2);
        assert!(!items[0].0.exists());
    }

    type LockedDaemons = (Arc<Policy>, Vec<(PathBuf, Usage)>, PathBuf);

    fn daemon_plist(label: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>{label}</string></dict></plist>"#
        )
    }

    /// `outside/locked/{d.plist, e.plist}` in a folder we cannot write.
    fn locked_daemons(s: &Sandbox) -> Option<LockedDaemons> {
        if unsafe { libc::geteuid() } == 0 {
            return None;
        }
        let dir = s.home.parent().unwrap().join("outside/locked");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("d.plist"), daemon_plist("com.example.d")).unwrap();
        fs::write(dir.join("e.txt"), "no label").unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let policy = Arc::new(
            Policy::new(&s.home, s.home.parent().unwrap().join("hold").as_path())
                .with_extra_root(&s.home.parent().unwrap().join("outside")),
        );
        let items = vec![
            (dir.join("d.plist"), Usage::new(10, 4096)),
            (dir.join("e.txt"), Usage::new(10, 4096)),
        ];
        Some((policy, items, dir))
    }

    fn port_run(bundle: &Path) -> PortRun {
        PortRun {
            op: ElevatedOp::Run {
                program: "/opt/local/bin/port".into(),
                name: "foo".into(),
            },
            bundle: bundle.to_path_buf(),
        }
    }

    fn start_with_runs(
        s: &Sandbox,
        policy: Arc<Policy>,
        items: Vec<(PathBuf, Usage)>,
        runs: Vec<PortRun>,
        e: Arc<FakeElevator>,
    ) -> DeleteJob {
        DeleteJob::start_guarded(
            s.holding.clone(),
            policy,
            items,
            DeleteMode::SoftOnly,
            e,
            Arc::new(|_| Vec::new()),
            runs,
        )
    }

    #[test]
    fn a_port_run_follows_the_moves_in_the_same_batch() {
        let s = sandbox();
        let Some((policy, items)) = locked_pair(&s) else {
            return;
        };
        let gone = s.home.parent().unwrap().join("outside/Foo.app");
        let elevator = Arc::new(FakeElevator::moving());
        let job = start_with_runs(&s, policy, items, vec![port_run(&gone)], elevator.clone());
        let (_, _, failures) = finished(&run_to_end(&job));
        unlock(&s);
        assert_eq!(failures, 0);
        let batches = elevator.batches.lock().unwrap();
        assert_eq!(batches.len(), 1, "one prompt");
        assert_eq!(batches[0].len(), 3);
        assert!(
            matches!(batches[0][2], ElevatedOp::Run { .. }),
            "run is last"
        );
    }

    #[test]
    fn a_port_only_job_runs_one_batch_without_items() {
        let s = sandbox();
        let gone = s.home.join("Foo.app");
        let elevator = Arc::new(FakeElevator::moving());
        let job = start_with_runs(
            &s,
            s.policy.clone(),
            Vec::new(),
            vec![port_run(&gone)],
            elevator.clone(),
        );
        let (_, _, failures) = finished(&run_to_end(&job));
        assert_eq!(failures, 0);
        assert_eq!(elevator.batches.lock().unwrap()[0].len(), 1);
    }

    #[test]
    fn a_port_run_whose_bundle_is_still_there_is_failed() {
        let s = sandbox();
        let still = s.home.join("Foo.app");
        fs::create_dir_all(&still).unwrap();
        let elevator = Arc::new(FakeElevator::moving());
        let job = start_with_runs(
            &s,
            s.policy.clone(),
            Vec::new(),
            vec![port_run(&still)],
            elevator,
        );
        let events = run_to_end(&job);
        assert_eq!(
            finished(&events).2,
            1,
            "the report said ok, the folder says no"
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, DeleteEvent::Failed { path, .. } if *path == still))
        );
    }

    #[test]
    fn a_failed_batch_fails_the_port_run_with_its_error() {
        let s = sandbox();
        let still = s.home.join("Foo.app");
        fs::create_dir_all(&still).unwrap();
        let elevator = Arc::new(FakeElevator::failing(ElevateError::Failed(
            "port: boom".into(),
        )));
        let job = start_with_runs(
            &s,
            s.policy.clone(),
            Vec::new(),
            vec![port_run(&still)],
            elevator,
        );
        let events = run_to_end(&job);
        let said = events.iter().find_map(|e| match e {
            DeleteEvent::Failed { error, .. } => Some(error.clone()),
            _ => None,
        });
        assert_eq!(said.as_deref(), Some("port: boom"));
    }

    #[test]
    fn a_cancelled_prompt_fails_the_port_run_and_leaves_the_bundle() {
        let s = sandbox();
        let still = s.home.join("Foo.app");
        fs::create_dir_all(&still).unwrap();
        let elevator = Arc::new(FakeElevator::failing(ElevateError::Cancelled));
        let job = start_with_runs(
            &s,
            s.policy.clone(),
            Vec::new(),
            vec![port_run(&still)],
            elevator,
        );
        assert_eq!(finished(&run_to_end(&job)).2, 1);
        assert!(still.exists());
    }

    #[test]
    fn items_moved_through_the_password_step_are_marked_elevated() {
        let s = sandbox();
        let Some((policy, items)) = locked_pair(&s) else {
            return;
        };
        let job = DeleteJob::start_with(
            s.holding.clone(),
            policy,
            items,
            DeleteMode::SoftOnly,
            Arc::new(FakeElevator::moving()),
        );
        let _ = run_to_end(&job);
        unlock(&s);
        let held = s.holding.list().unwrap();
        assert_eq!(held.len(), 2);
        assert!(held.iter().all(|i| i.elevated));
    }

    #[test]
    fn plain_moves_are_not_marked_elevated() {
        let s = sandbox();
        let items = two_files(&s);
        let job = DeleteJob::start(
            s.holding.clone(),
            s.policy.clone(),
            items,
            DeleteMode::SoftOnly,
        );
        let _ = run_to_end(&job);
        assert!(s.holding.list().unwrap().iter().all(|i| !i.elevated));
    }

    #[test]
    fn a_payload_that_landed_keeps_its_entry_even_if_the_original_reappears() {
        let s = sandbox();
        let Some((policy, items)) = locked_pair(&s) else {
            return;
        };
        let (a, b) = (items[0].0.clone(), items[1].0.clone());
        let elevator = Arc::new(FakeElevator::moving());
        {
            // An updater puts its file back right after the move.
            let a = a.clone();
            *elevator.after.lock().unwrap() = Some(Box::new(move || {
                fs::write(&a, "recreated").unwrap();
            }));
        }
        let job = DeleteJob::start_with(
            s.holding.clone(),
            policy,
            items,
            DeleteMode::SoftOnly,
            elevator,
        );
        let events = run_to_end(&job);
        unlock(&s);
        assert_eq!(finished(&events).2, 0, "both moved, nothing failed");
        let held = s.holding.list().unwrap();
        assert_eq!(held.len(), 2, "no payload without an entry");
        for i in &held {
            let payload = s.holding.dir().join("items").join(&i.id).join("payload");
            assert!(payload.exists(), "{payload:?}");
        }
        assert!(a.exists() && !b.exists());
    }

    #[test]
    fn a_launch_daemon_gets_a_bootout_before_its_move() {
        let s = sandbox();
        let Some((policy, items, dir)) = locked_daemons(&s) else {
            return;
        };
        let elevator = Arc::new(FakeElevator::moving());
        *elevator.daemons.lock().unwrap() = dir.clone();
        let job = DeleteJob::start_with(
            s.holding.clone(),
            policy,
            items,
            DeleteMode::SoftOnly,
            elevator.clone(),
        );
        let (_, _, failures) = finished(&run_to_end(&job));
        unlock(&s);
        assert_eq!(failures, 0);
        let batches = elevator.batches.lock().unwrap();
        assert_eq!(batches.len(), 1, "still one prompt");
        let names: Vec<&str> = batches[0]
            .iter()
            .map(|o| match o {
                ElevatedOp::Bootout { .. } => "bootout",
                ElevatedOp::Mv(_) => "mv",
                _ => "other",
            })
            .collect();
        assert_eq!(
            names,
            ["bootout", "mv", "mv"],
            "the plain file has no bootout"
        );
        assert_eq!(
            batches[0][0],
            ElevatedOp::Bootout {
                target: "system/com.example.d".into()
            }
        );
    }

    #[test]
    fn a_daemon_still_running_after_bootout_is_left_and_says_so() {
        let s = sandbox();
        let Some((policy, items, dir)) = locked_daemons(&s) else {
            return;
        };
        let elevator = Arc::new(FakeElevator::moving());
        *elevator.daemons.lock().unwrap() = dir.clone();
        elevator
            .still_loaded
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let job = DeleteJob::start_with(
            s.holding.clone(),
            policy,
            items,
            DeleteMode::SoftOnly,
            elevator,
        );
        let events = run_to_end(&job);
        unlock(&s);
        let (moved, _, failures) = finished(&events);
        assert_eq!((moved.size, failures), (10, 1), "the plain file moved");
        assert!(dir.join("d.plist").exists());
        let said = events.iter().find_map(|e| match e {
            DeleteEvent::Failed { path, error } if path.ends_with("d.plist") => Some(error.clone()),
            _ => None,
        });
        assert!(said.is_some_and(|m| m.contains("still running")));
    }

    #[test]
    fn every_item_is_offered_to_stop_agent_before_its_move() {
        let s = sandbox();
        let items = two_files(&s);
        let elevator = Arc::new(FakeElevator::moving());
        let job = DeleteJob::start_with(
            s.holding.clone(),
            s.policy.clone(),
            items.clone(),
            DeleteMode::SoftOnly,
            elevator.clone(),
        );
        let _ = run_to_end(&job);
        let asked = elevator.stopped.lock().unwrap().clone();
        assert_eq!(asked, vec![items[0].0.clone(), items[1].0.clone()]);
    }

    #[test]
    fn an_item_swapped_after_booking_is_left_and_reported_changed() {
        let s = sandbox();
        let Some((policy, items)) = locked_pair(&s) else {
            return;
        };
        let (a, b) = (items[0].0.clone(), items[1].0.clone());
        let elevator = Arc::new(FakeElevator::moving());
        {
            // Between the booking and the password: `a` becomes another object.
            let a = a.clone();
            *elevator.before.lock().unwrap() = Some(Box::new(move || {
                let dir = a.parent().unwrap();
                fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
                fs::remove_file(&a).unwrap();
                fs::write(&a, "someone else's file").unwrap();
            }));
        }
        let job = DeleteJob::start_with(
            s.holding.clone(),
            policy,
            items,
            DeleteMode::SoftOnly,
            elevator,
        );
        let events = run_to_end(&job);
        unlock(&s);
        let (moved, _, failures) = finished(&events);
        assert_eq!((moved.size, failures), (10, 1), "b moved, a stayed");
        assert!(a.exists() && !b.exists());
        let said = events.iter().find_map(|e| match e {
            DeleteEvent::Failed { path, error } if *path == a => Some(error.clone()),
            _ => None,
        });
        assert!(
            said.is_some_and(|m| m.contains("changed since the review")),
            "the result says why"
        );
        assert_eq!(s.holding.list().unwrap().len(), 1, "no stale entry for a");
    }

    #[test]
    fn cancelled_elevation_leaves_no_manifest_entry_and_reports_failures() {
        let s = sandbox();
        let Some((policy, items)) = locked_pair(&s) else {
            return;
        };
        let elevator = Arc::new(FakeElevator::failing(ElevateError::Cancelled));
        let job = DeleteJob::start_with(
            s.holding.clone(),
            policy,
            items.clone(),
            DeleteMode::SoftOnly,
            elevator,
        );
        let events = run_to_end(&job);
        unlock(&s);
        let (moved, _, failures) = finished(&events);
        assert_eq!((moved.size, failures), (0, 2));
        assert!(items[0].0.exists() && items[1].0.exists(), "nothing moved");
        assert!(
            s.holding.list().unwrap().is_empty(),
            "no stale manifest entry"
        );
        let slots = fs::read_dir(s.home.parent().unwrap().join("hold/items"))
            .unwrap()
            .count();
        assert_eq!(slots, 0, "no empty slot folders left");
    }

    #[test]
    fn normal_items_do_not_reach_the_elevator() {
        let s = sandbox();
        let items = two_files(&s);
        let elevator = Arc::new(FakeElevator::moving());
        let job = DeleteJob::start_with(
            s.holding.clone(),
            s.policy.clone(),
            items,
            DeleteMode::SoftOnly,
            elevator.clone(),
        );
        let (_, _, failures) = finished(&run_to_end(&job));
        assert_eq!(failures, 0);
        assert!(elevator.batches.lock().unwrap().is_empty());
    }

    #[test]
    fn an_item_the_guard_reports_in_use_is_not_moved() {
        let s = sandbox();
        let items = two_files(&s);
        let busy = items[0].0.clone();
        let other = items[1].0.clone();
        let guard: InUse = {
            let busy = busy.clone();
            Arc::new(move |_| vec![(busy.clone(), "in use by Safari".to_string())])
        };
        let job = DeleteJob::start_guarded(
            s.holding.clone(),
            s.policy.clone(),
            items,
            DeleteMode::SoftOnly,
            Arc::new(crate::elevate::NoElevator),
            guard,
            Vec::new(),
        );
        let events = run_to_end(&job);
        assert!(busy.exists(), "left where it was");
        assert!(!other.exists(), "the other item moved");
        let failed: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                DeleteEvent::Failed { path, error } => Some((path.clone(), error.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].0, busy);
        assert_eq!(failed[0].1, "in use by Safari: left where it was");
        assert_eq!(finished(&events).2, 1);
    }

    fn finished(events: &[DeleteEvent]) -> (Usage, Usage, usize) {
        match events.last() {
            Some(DeleteEvent::Finished {
                moved,
                emptied,
                failures,
            }) => (*moved, *emptied, *failures),
            other => panic!("last event not Finished: {}", other.is_some()),
        }
    }

    #[test]
    fn soft_only_job_moves_items_and_reports() {
        let s = sandbox();
        let items = two_files(&s);
        let job = DeleteJob::start(
            Arc::clone(&s.holding),
            Arc::clone(&s.policy),
            items,
            DeleteMode::SoftOnly,
        );
        let events = run_to_end(&job);
        let (moved, emptied, failures) = finished(&events);
        assert_eq!(moved, Usage::new(300, 8192));
        assert_eq!(emptied, Usage::new(0, 0));
        assert_eq!(failures, 0);
        let dones: Vec<usize> = events
            .iter()
            .filter_map(|e| match e {
                DeleteEvent::Progress { done, .. } => Some(*done),
                _ => None,
            })
            .collect();
        assert_eq!(dones, [1, 2]);
        assert_eq!(s.holding.list().unwrap().len(), 2);
        assert!(!s.home.join("p/a").exists());
    }

    #[test]
    fn progress_reports_on_disk_size_too() {
        let s = sandbox();
        let items = two_files(&s);
        let job = DeleteJob::start(
            Arc::clone(&s.holding),
            Arc::clone(&s.policy),
            items,
            DeleteMode::SoftOnly,
        );
        let events = run_to_end(&job);
        let last = events
            .iter()
            .rev()
            .find_map(|e| match e {
                DeleteEvent::Progress { usage, .. } => Some(*usage),
                _ => None,
            })
            .unwrap();
        assert_eq!(last, Usage::new(300, 8192));
    }

    #[test]
    fn soft_then_empty_job_removes_everything() {
        let s = sandbox();
        let items = two_files(&s);
        let job = DeleteJob::start(
            Arc::clone(&s.holding),
            Arc::clone(&s.policy),
            items,
            DeleteMode::SoftThenEmpty,
        );
        let events = run_to_end(&job);
        let (moved, emptied, failures) = finished(&events);
        assert_eq!(moved, Usage::new(300, 8192));
        assert_eq!(emptied, Usage::new(300, 8192));
        assert_eq!(failures, 0);
        assert!(s.holding.list().unwrap().is_empty());
        let totals: Vec<usize> = events
            .iter()
            .filter_map(|e| match e {
                DeleteEvent::Progress { total, .. } => Some(*total),
                _ => None,
            })
            .collect();
        assert!(totals.iter().all(|t| *t == 4), "{totals:?}");
    }

    #[test]
    fn protected_item_fails_but_job_continues() {
        let s = sandbox();
        fs::create_dir_all(s.home.join("Documents")).unwrap();
        write(&s.home.join("p/a"), 100);
        let items = vec![
            (s.home.join("Documents"), Usage::new(0, 0)),
            (s.home.join("p/a"), Usage::new(100, 4096)),
        ];
        let job = DeleteJob::start(
            Arc::clone(&s.holding),
            Arc::clone(&s.policy),
            items,
            DeleteMode::SoftOnly,
        );
        let events = run_to_end(&job);
        let failed = events
            .iter()
            .filter(|e| matches!(e, DeleteEvent::Failed { .. }))
            .count();
        assert_eq!(failed, 1);
        let (moved, _, failures) = finished(&events);
        assert_eq!((moved, failures), (Usage::new(100, 4096), 1));
        assert!(s.home.join("Documents").exists());
        assert!(!s.home.join("p/a").exists());
    }

    #[test]
    fn empty_item_list_finishes_immediately() {
        let s = sandbox();
        let job = DeleteJob::start(
            Arc::clone(&s.holding),
            Arc::clone(&s.policy),
            Vec::new(),
            DeleteMode::SoftThenEmpty,
        );
        let events = run_to_end(&job);
        assert_eq!(events.len(), 1);
    }

    fn held_items(s: &Sandbox, files: &[(&str, usize)]) -> Vec<HeldItem> {
        let mut out = Vec::new();
        for (rel, n) in files {
            write(&s.home.join(rel), *n);
            let usage = Usage::new(*n as u64, 4096);
            out.push(
                s.holding
                    .move_in(&s.policy, &s.home.join(rel), usage)
                    .unwrap(),
            );
        }
        out
    }

    #[test]
    fn progress_covers_both_phases_in_bytes() {
        let s = sandbox();
        let items = two_files(&s);
        let job = DeleteJob::start(
            Arc::clone(&s.holding),
            Arc::clone(&s.policy),
            items,
            DeleteMode::SoftThenEmpty,
        );
        let events = run_to_end(&job);
        let progress: Vec<(Usage, Usage, Phase)> = events
            .iter()
            .filter_map(|e| match e {
                DeleteEvent::Progress {
                    usage, of, phase, ..
                } => Some((*usage, *of, *phase)),
                _ => None,
            })
            .collect();
        assert!(
            progress
                .iter()
                .all(|(_, of, _)| *of == Usage::new(600, 16384))
        );
        let last = progress.last().unwrap();
        assert_eq!(last.0.size, 600, "300 moved + 300 deleted");
        // Every Moving event comes before every Deleting event.
        let first_delete = progress
            .iter()
            .position(|p| p.2 == Phase::Deleting)
            .unwrap();
        assert!(
            progress[..first_delete]
                .iter()
                .all(|p| p.2 == Phase::Moving)
        );
        assert!(
            progress[first_delete..]
                .iter()
                .all(|p| p.2 == Phase::Deleting)
        );
        // Bytes never go backwards.
        assert!(progress.windows(2).all(|w| w[1].0.size >= w[0].0.size));
    }

    #[test]
    fn empty_held_job_deletes_what_is_held_and_reports() {
        let s = sandbox();
        let items = held_items(&s, &[("p/a", 100), ("p/b", 200)]);
        let job = DeleteJob::empty_held(Arc::clone(&s.holding), items);
        let events = run_to_end(&job);
        let (moved, emptied, failures) = finished(&events);
        assert_eq!(moved, Usage::default());
        assert_eq!(emptied, Usage::new(300, 8192));
        assert_eq!(failures, 0);
        assert!(s.holding.list().unwrap().is_empty());
        let phases: Vec<Phase> = events
            .iter()
            .filter_map(|e| match e {
                DeleteEvent::Progress { phase, .. } => Some(*phase),
                _ => None,
            })
            .collect();
        assert!(!phases.is_empty());
        assert!(phases.iter().all(|p| *p == Phase::Deleting));
    }

    #[test]
    fn empty_held_job_with_a_big_tree_ends_with_full_progress() {
        let s = sandbox();
        for i in 0..30 {
            for j in 0..20 {
                write(&s.home.join(format!("big/d{i}/f{j}")), 1);
            }
        }
        let item = s
            .holding
            .move_in(&s.policy, &s.home.join("big"), Usage::new(600, 4096 * 600))
            .unwrap();
        let job = DeleteJob::empty_held(Arc::clone(&s.holding), vec![item]);
        let events = run_to_end(&job);
        let (_, emptied, failures) = finished(&events);
        assert_eq!((emptied.size, failures), (600, 0));
        assert!(s.holding.list().unwrap().is_empty());
        let last = events
            .iter()
            .rev()
            .find_map(|e| match e {
                DeleteEvent::Progress { usage, of, .. } => Some((*usage, *of)),
                _ => None,
            })
            .unwrap();
        assert_eq!(last.0.size, last.1.size.min(last.0.size));
        assert!(last.0.size >= 600);
    }

    #[test]
    fn empty_held_job_tolerates_a_stale_entry() {
        let s = sandbox();
        let items = held_items(&s, &[("p/a", 100)]);
        // Simulate a crash between manifest write and move: payload missing.
        std::fs::remove_dir_all(s.holding.dir().join("items").join(&items[0].id)).unwrap();
        let job = DeleteJob::empty_held(Arc::clone(&s.holding), items);
        let events = run_to_end(&job);
        let (_, _, failures) = finished(&events);
        assert_eq!(failures, 0, "a missing payload just clears the entry");
        assert!(s.holding.list().unwrap().is_empty());
    }
}

/// What happened while cleanup commands ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandEvent {
    Started {
        index: usize,
        total: usize,
        line: String,
    },
    Done {
        line: String,
        ok: bool,
        /// Stopped on request, or never started because of a cancel.
        cancelled: bool,
        output_tail: String,
    },
    Finished,
}

/// Tool cleanup commands running one after another on their own thread. A
/// command that fails does not stop the ones after it; a cancel stops the
/// running one and skips the rest.
pub struct CommandJob {
    rx: mpsc::Receiver<CommandEvent>,
    thread: thread::JoinHandle<()>,
}

impl CommandJob {
    pub fn start(
        runner: Arc<dyn CommandRunner>,
        specs: Vec<CommandSpec>,
        ctl: Arc<RunControl>,
    ) -> CommandJob {
        let (tx, rx) = mpsc::channel();
        let thread = thread::spawn(move || {
            let total = specs.len();
            for (index, spec) in specs.iter().enumerate() {
                let line = spec.display();
                if ctl.cancelled() {
                    let _ = tx.send(CommandEvent::Done {
                        line,
                        ok: false,
                        cancelled: true,
                        output_tail: "not run (cancelled)".to_string(),
                    });
                    continue;
                }
                let _ = tx.send(CommandEvent::Started {
                    index,
                    total,
                    line: line.clone(),
                });
                let result = runner.run(spec, &ctl);
                let _ = tx.send(CommandEvent::Done {
                    line,
                    ok: result.ok,
                    cancelled: result.cancelled,
                    output_tail: result.output_tail,
                });
            }
            let _ = tx.send(CommandEvent::Finished);
        });
        CommandJob { rx, thread }
    }

    /// Everything that happened since the last poll (never blocks).
    pub fn poll(&self) -> Vec<CommandEvent> {
        self.rx.try_iter().collect()
    }

    /// Has the job's thread ended? After it has, one more `poll` returns all
    /// it will ever report (a thread that panicked reports no `Finished`).
    pub fn thread_ended(&self) -> bool {
        self.thread.is_finished()
    }
}

#[cfg(test)]
mod command_tests {
    use super::*;
    use crate::catalog::command::FakeRunner;
    use std::time::{Duration, Instant};

    fn drain(job: &CommandJob) -> Vec<CommandEvent> {
        let mut all = Vec::new();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(120) {
            all.extend(job.poll());
            if all.last() == Some(&CommandEvent::Finished) {
                return all;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("command job did not finish: {all:?}");
    }

    #[test]
    fn commands_run_in_order_and_report_each_result() {
        let fake = Arc::new(FakeRunner::new(&[]).failing(&["b x"]));
        let job = CommandJob::start(
            fake.clone(),
            vec![
                CommandSpec::new("a", &["x"]),
                CommandSpec::new("b", &["x"]),
                CommandSpec::new("c", &["x"]),
            ],
            RunControl::new(),
        );
        let events = drain(&job);
        let done: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                CommandEvent::Done { line, ok, .. } => Some((line.as_str(), *ok)),
                _ => None,
            })
            .collect();
        assert_eq!(done, [("a x", true), ("b x", false), ("c x", true)]);
        assert_eq!(fake.calls().len(), 3, "a failure does not stop the rest");
        assert!(matches!(
            events[0],
            CommandEvent::Started {
                index: 0,
                total: 3,
                ..
            }
        ));
    }

    #[test]
    fn polling_does_not_wait_for_a_slow_command() {
        let fake = Arc::new(FakeRunner::new(&[]).slow(Duration::from_millis(300)));
        let job = CommandJob::start(fake, vec![CommandSpec::new("a", &[])], RunControl::new());
        let started = Instant::now();
        let _ = job.poll();
        assert!(started.elapsed() < Duration::from_millis(100));
        drain(&job);
    }

    #[test]
    fn an_empty_list_finishes_at_once() {
        let job = CommandJob::start(
            Arc::new(FakeRunner::new(&[])),
            Vec::new(),
            RunControl::new(),
        );
        assert_eq!(drain(&job), [CommandEvent::Finished]);
    }

    #[test]
    fn cancelling_stops_the_running_command_and_skips_the_rest() {
        let fake = Arc::new(FakeRunner::new(&[]).waiting_for_cancel());
        let ctl = RunControl::new();
        let job = CommandJob::start(
            fake.clone(),
            vec![
                CommandSpec::new("a", &[]),
                CommandSpec::new("b", &[]),
                CommandSpec::new("c", &[]),
            ],
            Arc::clone(&ctl),
        );
        // Wait until the first one is running, then cancel.
        let start = Instant::now();
        while fake.calls().is_empty() && start.elapsed() < Duration::from_secs(120) {
            thread::sleep(Duration::from_millis(5));
        }
        ctl.cancel();
        let events = drain(&job);
        let done: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                CommandEvent::Done {
                    line,
                    ok,
                    cancelled,
                    output_tail,
                } => Some((line.clone(), *ok, *cancelled, output_tail.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(done.len(), 3);
        assert_eq!(
            (done[0].1, done[0].2),
            (false, true),
            "the running one was stopped"
        );
        assert!(done[1].3.contains("not run") && done[2].3.contains("not run"));
        assert_eq!(fake.calls().len(), 1, "b and c never started");
    }

    #[test]
    fn a_cancel_before_the_first_command_runs_nothing() {
        let fake = Arc::new(FakeRunner::new(&[]));
        let ctl = RunControl::new();
        ctl.cancel();
        let job = CommandJob::start(fake.clone(), vec![CommandSpec::new("a", &[])], ctl);
        let events = drain(&job);
        assert!(fake.calls().is_empty());
        assert!(
            matches!(
                events[0],
                CommandEvent::Done {
                    cancelled: true,
                    ..
                }
            ),
            "{events:?}"
        );
    }
}
