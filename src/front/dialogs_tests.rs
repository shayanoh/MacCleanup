//! The dialogs drawn for real (nsh into ratatui's `TestBackend`) and driven by
//! real keys: a dialog with a long list keeps its title and buttons on screen.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use nsh_core::prelude::*;
use nsh_platform_tui::{AppOptions, AppView, Root, RunEvent};
use ratatui_core::backend::TestBackend;
use ratatui_core::terminal::Terminal;
use ratatui_crossterm::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use super::ui::{Ctx, review_at_end};
use crate::bridge::{Bridge, Snapshot};
use crate::catalog::command::CommandSpec;
use crate::session::{CommandOutcome, Dialog, FinishInfo, Manual, Review, ReviewCommand};
use crate::usage::Usage;

/// The snapshot the test root shows next; nsh runs the app on its own thread.
static NEXT: Mutex<Option<Snapshot>> = Mutex::new(None);
/// A review was taken to have been scrolled to its end.
static SEEN_END: Mutex<bool> = Mutex::new(false);
/// One app at a time: they share the statics above.
static ONE: Mutex<()> = Mutex::new(());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[component]
fn Dialogs() -> impl IntoElement {
    let ctx = Ctx::new();
    super::keys::bind_all(ctx);
    effect(move || {
        if super::dialogs::kind(ctx) == "review" && review_at_end(ctx) {
            *lock(&SEEN_END) = true;
        }
    });
    set_interval(Duration::from_millis(5), move || {
        if let Some(snap) = lock(&NEXT).take() {
            // grown in already: the app's own clock is not running here
            ctx.grow.set(1.0);
            ctx.grow_of
                .set(match snap.dialog.as_ref().map(|d| &d.body) {
                    Some(crate::bridge::DialogBody::Finish { .. }) => "finish",
                    Some(crate::bridge::DialogBody::Manual { .. }) => "manual",
                    _ => "review",
                });
            ctx.snap.set(Some(snap));
        }
    });
    super::dialogs::overlay(ctx)
}

fn snapshot(dialog: Dialog) -> Snapshot {
    let (_dir, _home, mut session) = crate::testutil::session(&[]);
    session.open_dialog(dialog);
    Bridge::new(session).snapshot()
}

struct Screen {
    view: AppView,
    terminal: Terminal<TestBackend>,
    _one: MutexGuard<'static, ()>,
}

impl Screen {
    fn open(dialog: Dialog) -> Screen {
        let one = lock(&ONE);
        *lock(&SEEN_END) = false;
        *lock(&NEXT) = Some(snapshot(dialog));
        let mut view = AppView::new(AppOptions::default());
        view.load(Root::of::<Dialogs>()).unwrap();
        Screen {
            view,
            terminal: Terminal::new(TestBackend::new(100, 30)).unwrap(),
            _one: one,
        }
    }

    /// Draws for a moment, so commits, layouts and scrolls have all landed.
    fn settle(&mut self) -> String {
        let end = Instant::now() + Duration::from_millis(600);
        loop {
            let view = &mut self.view;
            self.terminal.draw(|f| view.render(f, f.area())).unwrap();
            if Instant::now() > end {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let buffer = self.terminal.backend().buffer();
        buffer
            .content
            .chunks(usize::from(buffer.area.width))
            .map(|row| row.iter().map(|c| c.symbol()).collect::<String>() + "\n")
            .collect()
    }

    fn press(&mut self, code: KeyCode, modifiers: KeyModifiers) {
        let event = Event::Key(KeyEvent::new(code, modifiers));
        match super::tui_input::convert(event) {
            RunEvent::Input(input) => {
                self.view.handle(input);
            }
            _ => panic!("the key was not converted"),
        }
    }

    /// The list is longer than the screen: `top` and `buttons` stay visible,
    /// `G` reaches `last` and `g` goes back.
    fn assert_scrolls(&mut self, top: &[&str], buttons: &str, first: &str, last: &str) {
        let shown = self.settle();
        for words in top.iter().chain([&buttons, &first]) {
            assert!(shown.contains(words), "no {words:?} in:\n{shown}");
        }
        assert!(!shown.contains(last), "nothing to scroll:\n{shown}");
        self.press(KeyCode::Char('G'), KeyModifiers::SHIFT);
        let shown = self.settle();
        for words in top.iter().chain([&buttons, &last]) {
            assert!(shown.contains(words), "no {words:?} after G in:\n{shown}");
        }
        self.press(KeyCode::Char('g'), KeyModifiers::NONE);
        let shown = self.settle();
        assert!(shown.contains(first), "g did not go back:\n{shown}");
    }
}

fn command(i: usize) -> ReviewCommand {
    ReviewCommand {
        id: format!("cmd:{i}"),
        tool: "tool".into(),
        line: format!("tool clean item-{i:03}"),
        spec: CommandSpec::new("tool", &[]),
        up_to: 0,
        path: PathBuf::new(),
        can_force: false,
        force: false,
        group: Vec::new(),
        warn: None,
    }
}

fn finished(commands: usize) -> Dialog {
    Dialog::Finish(FinishInfo {
        moved: Usage::default(),
        emptied: Usage::default(),
        free_before: 0,
        free_after: 0,
        failures: 0,
        first_failure: None,
        commands: (0..commands)
            .map(|i| CommandOutcome {
                line: format!("tool clean item-{i:03}"),
                ok: true,
                cancelled: false,
                note: "ok".into(),
                lock_wait: false,
            })
            .collect(),
        retry: Vec::new(),
        started_tick: 0,
        vm_disk: None,
        hints: Vec::new(),
    })
}

#[test]
fn a_long_finish_dialog_scrolls_and_keeps_its_buttons() {
    Screen::open(finished(60)).assert_scrolls(
        &["Commands finished"],
        "Done",
        "item-000",
        "item-059",
    );
}

#[test]
fn a_long_run_these_yourself_dialog_scrolls_and_keeps_its_buttons() {
    let dialog = Dialog::Manual(Manual {
        reason: "cancelled".into(),
        lines: (0..60).map(|i| format!("sudo mv item-{i:03}")).collect(),
        copied: false,
        slots: Vec::new(),
        restore: None,
    });
    Screen::open(dialog).assert_scrolls(
        &["Run these yourself"],
        "I ran the commands",
        "item-000",
        "item-059",
    );
}

/// The dialogs share one scroll position and size; a review must not count as
/// seen because of what an earlier, shorter dialog measured.
#[test]
fn a_review_after_another_dialog_still_has_to_be_scrolled() {
    let mut screen = Screen::open(finished(1));
    screen.settle();
    let review = Dialog::Review(Review {
        items: Vec::new(),
        commands: (0..60).map(command).collect(),
        total: Usage::default(),
        space_ready: true,
        space: Default::default(),
        problems: Vec::new(),
    });
    let mut review = snapshot(review);
    // one session would have numbered it after the finish dialog
    if let Some(d) = &mut review.dialog {
        d.id += 1;
    }
    *lock(&NEXT) = Some(review);
    let shown = screen.settle();
    assert!(shown.contains("item-000"), "{shown}");
    assert!(!*lock(&SEEN_END), "unseen commands were unlocked:\n{shown}");
    // and it does count once the end is really reached
    screen.press(KeyCode::Char('G'), KeyModifiers::SHIFT);
    let shown = screen.settle();
    assert!(*lock(&SEEN_END), "the end was not noticed:\n{shown}");
}
