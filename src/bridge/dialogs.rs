//! What the page is told about the dialog showing. Every text is cleaned here.

use serde::Serialize;

use super::snapshot::{clean_name, clean_text, page_size};
use super::timemachine::{marked_among, marked_note};
use crate::catalog::lock_hint;
use crate::docker::analysis::TRIM_ITEM;
use crate::jobs::Phase;
use crate::safety::Safety;
use crate::session::{Dialog, ForeverTarget, Review, Session, is_docker_id, is_snapshot_id};
use crate::snapshots::describe::command_figure;

/// Review rows sent; a longer review says how many more there are.
// shortcut: the rest cannot be scrolled to in the page; window them if
// reviews this long turn up.
pub const REVIEW_CAP: usize = 2000;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DialogView {
    /// Commands about this dialog carry this number back.
    pub id: u64,
    /// Confirming asks again in a native dialog.
    pub needs_y: bool,
    #[serde(flatten)]
    pub body: DialogBody,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DialogBody {
    Review(ReviewView),
    Irreversible(ReviewView),
    CheckUpdates {
        text: String,
    },
    ConfirmForever {
        /// One item's name, or `None` for everything in ToBeDeleted.
        name: Option<String>,
        count: usize,
        disk: u64,
    },
    /// Restoring something root owned asks for the password.
    ConfirmRestore {
        name: String,
        original: String,
    },
    Deleting {
        phase: &'static str,
        done: usize,
        total: usize,
        disk: u64,
        of: u64,
        current: String,
        /// The running command's last line, while a command runs.
        last_line: Option<String>,
        /// How long it has run, while a command runs.
        running: Option<String>,
        /// Why it may be waiting.
        hint: Option<&'static str>,
        cancelling: bool,
    },
    Finish {
        moved: u64,
        emptied: u64,
        /// Truly freed this session: free space now minus at the start.
        freed: u64,
        free_before: u64,
        free_after: u64,
        failures: usize,
        first_failure: Option<String>,
        commands: Vec<OutcomeView>,
        can_retry: bool,
        /// Free space is still being watched after a delete; `free_after`
        /// follows it.
        settling: bool,
        /// `Docker.raw` on the Mac before and after Docker commands.
        vm_disk: Option<(u64, u64)>,
        /// Config files that still mention what was removed.
        hints: Vec<String>,
    },
    Notice {
        text: String,
    },
    Manual {
        reason: String,
        lines: Vec<String>,
        copied: bool,
    },
    QuitWarning {
        count: usize,
        disk: u64,
    },
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ReviewView {
    pub items: Vec<ReviewItemView>,
    /// Items beyond [`REVIEW_CAP`].
    pub more: usize,
    pub commands: Vec<CommandView>,
    pub size: u64,
    pub disk: u64,
    /// What the whole selection frees; `None` while it is being worked out.
    pub frees: Option<u64>,
    pub free_now: u64,
    pub problems: Vec<String>,
    /// The session has been told the last command was drawn.
    pub commands_shown: bool,
    /// Only when the review holds Docker commands.
    pub docker: Option<DockerFigureView>,
    /// Only when the review deletes snapshots.
    pub snapshots: Option<SnapshotFigureView>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SnapshotFigureView {
    pub items: usize,
    /// The measured ones added up, as a range.
    pub measured: Option<String>,
    pub note: String,
    /// Nothing but snapshots is reviewed.
    pub only: bool,
}

fn snapshot_figure(r: &Review, session: &Session) -> Option<SnapshotFigureView> {
    let ids = r.commands.iter().map(|c| c.id.clone()).collect();
    let marked = marked_among(session, &ids)?;
    Some(SnapshotFigureView {
        items: marked.items,
        note: marked_note(&marked),
        measured: marked.measured,
        only: r.items.is_empty() && r.commands.iter().all(|c| is_snapshot_id(&c.id)),
    })
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DockerFigureView {
    /// What the removals free inside Docker, and how many there are.
    pub frees: Option<u64>,
    pub items: usize,
    /// The most the VM-disk trim can give back to the Mac.
    pub trim: Option<u64>,
    /// Nothing but Docker commands is reviewed.
    pub only: bool,
}

fn docker_figure(r: &Review, session: &Session) -> Option<DockerFigureView> {
    let docker = |c: &&crate::session::ReviewCommand| is_docker_id(&c.id);
    r.commands.iter().find(docker)?;
    let tray = session.docker_marked();
    let items = tray.iter().filter(|id| *id != TRIM_ITEM).count();
    Some(DockerFigureView {
        frees: session.docker_frees(),
        items,
        trim: (r.commands.iter())
            .find(|c| c.id == TRIM_ITEM)
            .map(|c| c.up_to),
        // Snapshot commands beside Docker's free nothing countable for the Mac.
        only: r.items.is_empty()
            && (r.commands.iter()).all(|c| docker(&c) || is_snapshot_id(&c.id)),
    })
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ReviewItemView {
    pub path: String,
    pub size: u64,
    pub disk: u64,
    pub safety: &'static str,
    pub needs_admin: bool,
    /// Said under the path (profile data).
    pub warn: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct CommandView {
    pub tool: String,
    pub line: String,
    /// The install that runs it: two can show the same line.
    pub program: String,
    pub up_to: u64,
    /// Said instead of "frees up to": what a snapshot holds, if measured.
    pub figure: Option<String>,
    pub warn: Option<String>,
    pub can_force: bool,
    pub force: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct OutcomeView {
    pub line: String,
    pub ok: bool,
    pub cancelled: bool,
    pub note: String,
    /// Said under a command that failed on a lock.
    pub hint: Option<&'static str>,
}

pub fn safety_name(s: Safety) -> &'static str {
    match s {
        Safety::Safe => "safe",
        Safety::Caution => "caution",
        Safety::Protected => "guard",
    }
}

fn review_view(r: &Review, session: &Session) -> ReviewView {
    ReviewView {
        items: r
            .items
            .iter()
            .take(REVIEW_CAP)
            .map(|i| ReviewItemView {
                path: clean_name(i.path.as_os_str()),
                size: i.usage.size,
                disk: i.usage.disk,
                safety: safety_name(i.safety),
                needs_admin: i.needs_admin,
                warn: i.warn.as_deref().map(clean_text),
            })
            .collect(),
        more: r.items.len().saturating_sub(REVIEW_CAP),
        commands: r
            .commands
            .iter()
            .map(|c| CommandView {
                tool: clean_text(&c.tool),
                line: clean_text(&c.line),
                program: clean_text(&c.spec.program),
                up_to: c.up_to,
                figure: command_figure(&session.snaps, &c.id, page_size),
                warn: c.warn.as_deref().map(clean_text),
                can_force: c.can_force,
                force: c.force,
            })
            .collect(),
        size: r.total.size,
        disk: r.total.disk,
        frees: r.space_ready.then(|| r.space.frees_all()),
        free_now: session.free_now,
        problems: r.problems.iter().map(|p| clean_text(p)).collect(),
        commands_shown: session.commands_shown,
        docker: docker_figure(r, session),
        snapshots: snapshot_figure(r, session),
    }
}

/// What a check sends, said before the first one.
pub(super) fn update_question(store: usize, feeds: usize) -> String {
    format!(
        "This uses the network. The ids of {store} App Store app(s) and your country code go to \
         Apple's public lookup, and {feeds} app(s) with their own feed are asked at their vendor's \
         address. Homebrew reports its own casks. No account and nothing that identifies you or \
         this Mac is sent. Nothing is installed."
    )
}

pub(super) fn dialog_view(dialog: &Dialog, session: &Session) -> DialogView {
    let needs_y = match dialog {
        Dialog::Review(r) => r.needs_y(),
        Dialog::Irreversible(_)
        | Dialog::CheckUpdates { .. }
        | Dialog::ConfirmForever(_)
        | Dialog::ConfirmRestore(_)
        | Dialog::QuitWarning(_) => true,
        _ => false,
    };
    let body = match dialog {
        Dialog::Review(r) => DialogBody::Review(review_view(r, session)),
        Dialog::Irreversible(r) => DialogBody::Irreversible(review_view(r, session)),
        Dialog::CheckUpdates { store, feeds } => DialogBody::CheckUpdates {
            text: update_question(*store, *feeds),
        },
        Dialog::ConfirmForever(ForeverTarget::Item { name, usage, .. }) => {
            DialogBody::ConfirmForever {
                name: Some(clean_text(name)),
                count: 1,
                disk: usage.disk,
            }
        }
        Dialog::ConfirmForever(ForeverTarget::All { count, usage }) => DialogBody::ConfirmForever {
            name: None,
            count: *count,
            disk: usage.disk,
        },
        Dialog::ConfirmRestore(t) => DialogBody::ConfirmRestore {
            name: clean_text(&t.name),
            original: clean_text(&t.original.to_string_lossy()),
        },
        Dialog::Deleting(p) => {
            let status = session
                .command_status()
                .filter(|_| p.phase == Phase::Command);
            DialogBody::Deleting {
                phase: match p.phase {
                    Phase::Moving => "moving",
                    Phase::Deleting => "deleting",
                    Phase::Command => "command",
                },
                done: p.done,
                total: p.total,
                disk: p.usage.disk,
                of: p.of.disk,
                current: clean_name(p.current.as_os_str()),
                cancelling: status.as_ref().is_some_and(|s| s.cancelling),
                running: status
                    .as_ref()
                    .map(|s| crate::fmt::duration(s.elapsed.unwrap_or_default())),
                hint: status.as_ref().and_then(|s| lock_hint(&s.last_line)),
                last_line: status.map(|s| clean_text(&s.last_line)),
            }
        }
        Dialog::Finish(f) => DialogBody::Finish {
            moved: f.moved.disk,
            emptied: f.emptied.disk,
            freed: session.accounting.freed(session.free_now),
            free_before: f.free_before,
            // Free space can lag a delete: the figure follows the disk.
            free_after: session.free_now,
            settling: session.snaps.settle.active(session.tick),
            failures: f.failures,
            first_failure: f.first_failure.as_deref().map(clean_text),
            commands: f
                .commands
                .iter()
                .map(|c| OutcomeView {
                    line: clean_text(&c.line),
                    ok: c.ok,
                    cancelled: c.cancelled,
                    note: clean_text(&c.note),
                    hint: lock_hint(&c.note).filter(|_| c.lock_wait),
                })
                .collect(),
            can_retry: !f.retry.is_empty(),
            vm_disk: f.vm_disk,
            hints: f.hints.iter().map(|h| clean_text(h)).collect(),
        },
        Dialog::Notice(text) => DialogBody::Notice {
            text: clean_text(text),
        },
        Dialog::Manual(m) => DialogBody::Manual {
            reason: clean_text(&m.reason),
            lines: m.lines.iter().map(|l| clean_text(l)).collect(),
            copied: m.copied,
        },
        Dialog::QuitWarning(w) => DialogBody::QuitWarning {
            count: w.count,
            disk: w.usage.disk,
        },
    };
    DialogView {
        id: session.dialog_id.raw(),
        needs_y,
        body,
    }
}
