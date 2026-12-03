//! Home's cursor and what its rows open. The figures are `session::home`.

use super::*;
use crate::session::ReminderKind;

/// One thing on Home that can be opened, named by what it is: the folders
/// reorder while a scan runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HomeRow {
    Folder(PathBuf),
    Reminder(ReminderKind),
}

impl App {
    /// The row the cursor is on among those drawn; the first when it names
    /// none of them.
    pub(crate) fn home_cursor(&self) -> Option<&HomeRow> {
        let drawn = |sel: &&HomeRow| self.home_hits.iter().any(|(_, r)| r == *sel);
        // Before the first frame nothing is drawn, so nothing can be opened.
        (self.home_sel.as_ref().filter(drawn)).or_else(|| self.home_hits.first().map(|(_, r)| r))
    }

    pub(super) fn home_move(&mut self, delta: i64) {
        let here = self
            .home_hits
            .iter()
            .position(|(_, r)| Some(r) == self.home_cursor())
            .unwrap_or(0);
        let next = step(here, delta, self.home_hits.len());
        self.home_sel = self.home_hits.get(next).map(|(_, r)| r.clone());
    }

    /// Enter on Home.
    pub(super) fn home_into(&mut self) {
        if let Some(row) = self.home_cursor().cloned() {
            self.open_home_row(row);
        }
    }

    pub(super) fn open_home_row(&mut self, row: HomeRow) {
        self.home_sel = Some(row.clone());
        match row {
            HomeRow::Folder(path) => {
                let Some(node) = self.stack[0].subdir(&path) else {
                    self.notice = Some("That folder is not in the scan any more".to_string());
                    return;
                };
                self.stack.truncate(1);
                self.stack.push(node);
                self.reset_filter();
                self.cursor = 0;
                self.offset = 0;
                self.rows.clear();
                self.goto(Screen::Explorer);
            }
            HomeRow::Reminder(kind) => self.goto(match kind {
                ReminderKind::Snapshots => Screen::Snapshots,
                ReminderKind::Docker => Screen::Docker,
                ReminderKind::Held => Screen::Holding,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{Env, env, wait_scan};
    use crate::usage::Usage;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn draw(app: &mut App) {
        let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
        t.draw(|f| crate::ui::draw(f, app)).unwrap();
    }

    fn home() -> Env {
        let mut e = env(&[("big/a", 900_000), ("mid/a", 300_000), ("tiny/a", 10)]);
        e.app.update(Action::GoTo(Screen::Home));
        e.app.focus = Focus::Sidebar; // as at startup
        draw(&mut e.app);
        e
    }

    fn rect_of(app: &App, name: &str) -> Rect {
        app.home_hits
            .iter()
            .find(|(_, r)| matches!(r, HomeRow::Folder(p) if p.ends_with(name)))
            .unwrap()
            .0
    }

    #[test]
    fn down_and_enter_open_the_second_folder() {
        let mut e = home();
        e.app.focus = Focus::Main;
        e.app.update(Action::Down);
        e.app.update(Action::Into);
        assert_eq!(e.app.screen, Screen::Explorer);
        assert!(e.app.current().path.ends_with("mid"));
        e.app.update(Action::Out);
        assert_eq!(e.app.current().path, e.home);
    }

    #[test]
    fn the_first_enter_from_the_menu_only_moves_focus() {
        let mut e = home();
        assert_eq!(e.app.focus, Focus::Sidebar);
        e.app.update(Action::Into);
        assert_eq!((e.app.screen, e.app.focus), (Screen::Home, Focus::Main));
    }

    #[test]
    fn one_click_on_a_folder_opens_it() {
        let mut e = home();
        let r = rect_of(&e.app, "mid");
        e.app.update(Action::Click { x: r.x + 3, y: r.y });
        assert_eq!(e.app.screen, Screen::Explorer);
        assert!(e.app.current().path.ends_with("mid"));
    }

    #[test]
    fn a_reminder_opens_its_page() {
        let mut e = home();
        e.app.accounting.record_soft_delete(Usage::new(10, 4096));
        draw(&mut e.app);
        e.app.focus = Focus::Main;
        e.app.update(Action::Bottom);
        e.app.update(Action::Into);
        assert_eq!(e.app.screen, Screen::Holding);
    }

    #[test]
    fn enter_opens_what_was_chosen_after_the_folders_reorder() {
        let mut e = home();
        e.app.focus = Focus::Main;
        e.app.update(Action::Down); // mid
        crate::testutil::write(&e.home.join("tiny/b"), 2_000_000);
        e.app.update(Action::RescanAll);
        wait_scan(&mut e.app);
        draw(&mut e.app);
        e.app.update(Action::Into);
        assert!(e.app.current().path.ends_with("mid"));
    }

    #[test]
    fn the_cursor_never_stays_on_a_row_that_is_not_drawn() {
        let mut e = home();
        e.app.focus = Focus::Main;
        e.app.update(Action::Down); // mid
        std::fs::remove_dir_all(e.home.join("mid")).unwrap();
        e.app.update(Action::RescanAll);
        wait_scan(&mut e.app);
        draw(&mut e.app);
        e.app.update(Action::Into);
        assert_eq!(e.app.screen, Screen::Explorer);
        assert!(e.app.current().path.ends_with("big"));
    }

    fn text(app: &mut App) -> String {
        let mut t = Terminal::new(TestBackend::new(100, 30)).unwrap();
        t.draw(|f| crate::ui::draw(f, app)).unwrap();
        t.backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    #[test]
    fn unread_folders_alone_do_not_say_full_disk_access_is_off() {
        use std::os::unix::fs::PermissionsExt;
        let mut e = home();
        let shut = e.home.join("shut");
        std::fs::create_dir(&shut).unwrap();
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
        e.app.update(Action::RescanAll);
        wait_scan(&mut e.app);
        e.app.fda_missing = false;
        let without = text(&mut e.app);
        e.app.fda_missing = true;
        let with = text(&mut e.app);
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(without.contains("1 folder could not be read"), "{without}");
        assert!(!without.contains("Full Disk Access is off"), "{without}");
        assert!(with.contains("Full Disk Access is off. 1 folder could not be read"));
    }

    #[test]
    fn a_folder_gone_since_it_was_drawn_says_so() {
        let mut e = home();
        e.app.focus = Focus::Main;
        std::fs::remove_dir_all(e.home.join("big")).unwrap();
        e.app.update(Action::RescanAll);
        wait_scan(&mut e.app);
        e.app.update(Action::Into); // not drawn again: still names big
        assert_eq!(e.app.screen, Screen::Home);
        assert!(e.app.notice.as_deref().unwrap().contains("not in the scan"));
    }
}
