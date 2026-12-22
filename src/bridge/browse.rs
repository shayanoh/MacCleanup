//! "Look inside" an image or volume as the web page sees it: one folder of
//! `BrowseState`, read-only. Folders and crumbs are named by a hash of the
//! source and the folder's path; the page never sends a path.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use serde::Serialize;

use super::lists::LINE_CAP;
use super::snapshot::clean_text;
use super::{Bridge, CommandError, PageName, SortKey};
use crate::docker::browse::{BrowseSort, BrowseState, FileEntry};

/// What the GUI remembers about the browser beyond [`BrowseState`].
#[derive(Default)]
pub(super) struct BrowseSide {
    filter: String,
    reversed: bool,
    /// The folders the last snapshot's ids name; `None` for a file.
    table: HashMap<String, Option<String>>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct BrowseView {
    /// What is looked into: `volume pgdata`.
    pub label: String,
    /// The top first; the last one is the folder shown.
    pub crumbs: Vec<CrumbView>,
    pub loading: bool,
    pub error: Option<String>,
    pub entries: Vec<EntryView>,
    /// Entries beyond [`LINE_CAP`].
    pub more: usize,
    /// Everything in the folder, whatever the filter.
    pub total: u64,
    pub items: usize,
    pub sort: &'static str,
    pub reversed: bool,
    pub filter: String,
    /// Why there are no entries, when there is no error to say it.
    pub empty: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct CrumbView {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct EntryView {
    pub id: String,
    pub name: String,
    pub hits: Vec<usize>,
    pub is_dir: bool,
    /// A folder counts everything below it.
    pub size: u64,
    pub mtime: i64,
    /// Part of the folder shown, 0..=1.
    pub share: f64,
}

fn entry_id(state: &BrowseState, path: &str) -> String {
    let mut hasher = DefaultHasher::new();
    // `label` tells a volume from an image of the same name.
    (&state.label, path).hash(&mut hasher);
    format!("f{:016x}", hasher.finish())
}

/// The folders from the top down to `dir`, as (name, path).
fn crumbs(label: &str, dir: &str) -> Vec<(String, String)> {
    let mut out = vec![(label.to_string(), "/".to_string())];
    let mut path = String::new();
    for part in dir.split('/').filter(|p| !p.is_empty()) {
        path.push('/');
        path.push_str(part);
        out.push((part.to_string(), path.clone()));
    }
    out
}

fn sort_name(sort: BrowseSort) -> &'static str {
    match sort {
        BrowseSort::Name => "name",
        BrowseSort::Size => "size",
        BrowseSort::Modified => "modified",
    }
}

impl Bridge {
    pub(super) fn browsing(&self) -> bool {
        self.page == PageName::Docker && self.session.dock.browse.is_some()
    }

    /// Take in a finished listing.
    pub(super) fn poll_listing(&mut self) {
        let query = crate::filter::parse(&self.browse.filter);
        self.session.poll_browse(&query);
    }

    /// The browser, while it is open. Remembers the ids handed out.
    pub(super) fn browse_view(&mut self) -> Option<BrowseView> {
        if !self.browsing() {
            return None;
        }
        let state = self.session.dock.browse.as_ref()?;
        let query = crate::filter::parse(&self.browse.filter);
        let mut table = HashMap::new();
        let crumbs = crumbs(&state.label, &state.dir)
            .into_iter()
            .map(|(name, path)| {
                let id = entry_id(state, &path);
                table.insert(id.clone(), Some(path));
                CrumbView {
                    id,
                    name: clean_text(&name),
                }
            })
            .collect();
        let total: u64 = state.all.iter().map(|e| e.size).sum();
        let mut shown: Vec<&FileEntry> = state
            .shown
            .iter()
            .filter_map(|&i| state.all.get(i))
            .collect();
        if self.browse.reversed {
            shown.reverse();
        }
        let more = shown.len().saturating_sub(LINE_CAP);
        let entries: Vec<EntryView> = shown
            .into_iter()
            .take(LINE_CAP)
            .map(|e| {
                let path = state.child_dir(&e.name);
                let id = entry_id(state, &path);
                table.insert(id.clone(), e.is_dir.then_some(path));
                EntryView {
                    id,
                    name: clean_text(&e.name),
                    hits: query.matches(&e.name).unwrap_or_default(),
                    is_dir: e.is_dir,
                    size: e.size,
                    mtime: e.mtime,
                    share: (e.size as f64 / total.max(1) as f64).min(1.0),
                }
            })
            .collect();
        let loading = state.loading();
        // Docker itself going away outranks the last listing.
        let error = (self.session.dock.error.as_ref().map(|e| e.message()))
            .or_else(|| state.error.clone().filter(|_| !loading))
            .map(|e| clean_text(&e));
        let empty = (entries.is_empty() && error.is_none()).then(|| {
            if loading {
                "(reading the folder\u{2026})"
            } else if !query.is_empty() {
                "(nothing matches the filter)"
            } else {
                "(empty)"
            }
            .to_string()
        });
        let view = BrowseView {
            label: clean_text(&state.label),
            crumbs,
            loading,
            error,
            entries,
            more,
            total,
            items: state.all.len(),
            sort: sort_name(state.sort),
            reversed: self.browse.reversed,
            filter: self.browse.filter.clone(),
            empty,
        };
        self.browse.table = table;
        Some(view)
    }

    pub(super) fn look_inside(&mut self, id: &str) -> Result<(), CommandError> {
        if self.page != PageName::Docker || self.browsing() {
            return Err(CommandError::WrongPage);
        }
        let line = self.resolve_docker(id)?;
        if !self.session.open_browse(&line.key, line.kind) {
            return Err(self.refused("that cannot be looked into"));
        }
        self.browse = BrowseSide::default();
        // Nothing on the page behind can be named while inside.
        self.docker.forget_ids();
        Ok(())
    }

    pub(super) fn browse_to(&mut self, id: &str) -> Result<(), CommandError> {
        if !self.browsing() {
            return Err(CommandError::WrongPage);
        }
        if self
            .session
            .dock
            .browse
            .as_ref()
            .is_some_and(|b| b.loading())
        {
            return Err(CommandError::Refused("still reading that folder".into()));
        }
        let dir = self
            .browse
            .table
            .get(id)
            .cloned()
            .ok_or(CommandError::UnknownRow)?
            .ok_or_else(|| CommandError::Refused("that is not a folder".into()))?;
        self.browse.filter.clear();
        self.session.list_dir(&dir);
        Ok(())
    }

    /// Back to the Docker page as it was; nothing is read again.
    pub(super) fn browse_back(&mut self) {
        self.session.dock.browse = None;
        self.browse = BrowseSide::default();
    }

    pub(super) fn filter_browse(&mut self, text: String) {
        self.browse.filter = text;
        let query = crate::filter::parse(&self.browse.filter);
        if let Some(b) = &mut self.session.dock.browse {
            b.refilter(&query);
        }
    }

    /// Sort by a column; again on the same one reverses.
    pub(super) fn sort_browse(&mut self, by: SortKey) -> Result<(), CommandError> {
        let sort = match by {
            SortKey::Name => BrowseSort::Name,
            SortKey::Size => BrowseSort::Size,
            SortKey::Modified => BrowseSort::Modified,
            _ => return Err(CommandError::Refused("this page has no such column".into())),
        };
        let query = crate::filter::parse(&self.browse.filter);
        if let Some(b) = &mut self.session.dock.browse {
            self.browse.reversed = sort == b.sort && !self.browse.reversed;
            b.set_sort(sort, &query);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;
    use crate::bridge::docker::tests::{CONTEXT, docker_with, id_of, view};
    use crate::bridge::{Bridge, Command, CommandError, PageName, SortKey};
    use crate::catalog::command::FakeRunner;

    macro_rules! fixture {
        ($name:literal) => {
            include_str!(concat!("../../tests/fixtures/docker/", $name))
        };
    }

    const ROOT: &str =
        "d\t4096\t1700000000\tsub\0f\t12\t1700000100\tb.txt\0f\t5\t1700000200\ta.txt\0";
    const SUB: &str = "f\t7\t1700000300\tinner\u{202e}.txt\0";

    fn browsing_fake() -> Arc<FakeRunner> {
        Arc::new(FakeRunner::new(&["docker"]).answering(&[
            ("context inspect", CONTEXT),
            ("/_ping", "OK"),
            ("/system/df", fixture!("system_df.json")),
            ("/containers/json?all=1", fixture!("containers.json")),
            // The longer path first: the first matching key answers.
            ("sh /data/sub", SUB),
            ("sh /data", ROOT),
        ]))
    }

    fn look(b: &mut Bridge, id: &str) -> Result<(), CommandError> {
        b.handle(Command::LookInside { id: id.into() }).map(|_| ())
    }

    fn to(b: &mut Bridge, id: &str) -> Result<(), CommandError> {
        b.handle(Command::BrowseTo { id: id.into() }).map(|_| ())
    }

    fn shown(b: &mut Bridge) -> BrowseView {
        b.snapshot().browse.expect("the browser")
    }

    fn listed(b: &mut Bridge) -> BrowseView {
        for _ in 0..24_000 {
            let v = shown(b);
            if !v.loading {
                return v;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the listing did not finish");
    }

    fn entry(v: &BrowseView, name: &str) -> String {
        v.entries
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("no entry {name}: {:?}", names(v)))
            .id
            .clone()
    }

    fn names(v: &BrowseView) -> Vec<&str> {
        v.entries.iter().map(|e| e.name.as_str()).collect()
    }

    /// A bridge looking at the top of the volume `pgdata`.
    fn inside() -> (tempfile::TempDir, Bridge) {
        let (d, mut b) = docker_with(browsing_fake());
        let id = id_of(&view(&mut b), "pgdata");
        look(&mut b, &id).unwrap();
        listed(&mut b);
        (d, b)
    }

    /// The page's JSON, as `gui-web/src/types.ts` spells it.
    #[test]
    fn the_pages_docker_commands_are_read() {
        for json in [
            r#"{"type":"look_inside","id":"d1"}"#,
            r#"{"type":"browse_to","id":"f1"}"#,
            r#"{"type":"browse_back"}"#,
            r#"{"type":"mark_needed","id":"d1","marked":true}"#,
            r#"{"type":"set_sort","by":"last_used"}"#,
            r#"{"type":"set_sort","by":"created"}"#,
            r#"{"type":"show","page":"docker"}"#,
        ] {
            assert!(serde_json::from_str::<Command>(json).is_ok(), "{json}");
        }
    }

    #[test]
    fn look_inside_lists_a_volume() {
        let (_d, mut b) = inside();
        let snap = b.snapshot();
        assert!(snap.docker.is_none(), "one view of the page at a time");
        assert!(snap.explorer.rows.is_empty());
        let v = snap.browse.unwrap();
        assert_eq!(v.label, "volume pgdata");
        assert_eq!(names(&v), ["sub", "b.txt", "a.txt"]);
        assert_eq!((v.items, v.total, v.sort), (3, 4113, "size"));
        assert_eq!(v.crumbs.len(), 1);
        assert!(v.error.is_none() && v.empty.is_none());
        let share: f64 = v.entries.iter().map(|e| e.share).sum();
        assert!((share - 1.0).abs() < 1e-9, "{share}");
    }

    #[test]
    fn a_container_cannot_be_looked_into() {
        let (_d, mut b) = docker_with(browsing_fake());
        let id = id_of(&view(&mut b), "old");
        let why = look(&mut b, &id).unwrap_err();
        assert!(why.to_string().contains("container"), "{why}");
        assert!(b.snapshot().browse.is_none());
        assert_eq!(look(&mut b, "nope"), Err(CommandError::UnknownRow));
    }

    #[test]
    fn a_folder_id_goes_in_and_a_crumb_goes_back() {
        let (_d, mut b) = inside();
        let v = shown(&mut b);
        let file = entry(&v, "a.txt");
        assert!(matches!(to(&mut b, &file), Err(CommandError::Refused(_))));
        to(&mut b, &entry(&v, "sub")).unwrap();
        let v = listed(&mut b);
        assert_eq!(
            v.crumbs.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["volume pgdata", "sub"]
        );
        assert_eq!(v.items, 1);
        to(&mut b, &v.crumbs[0].id).unwrap();
        assert_eq!(listed(&mut b).items, 3);
    }

    #[test]
    fn a_stale_or_repeated_id_is_refused_while_loading() {
        let (_d, mut b) = inside();
        let sub = entry(&shown(&mut b), "sub");
        to(&mut b, &sub).unwrap();
        assert!(matches!(to(&mut b, &sub), Err(CommandError::Refused(_))));
        let v = listed(&mut b);
        let inner = v.entries[0].id.clone();
        // The id names the folder, now the last crumb: sent again, same place.
        to(&mut b, &sub).unwrap();
        assert_eq!(listed(&mut b).crumbs.len(), 2);
        to(&mut b, &v.crumbs[0].id).unwrap();
        listed(&mut b);
        assert_eq!(to(&mut b, &inner), Err(CommandError::UnknownRow));
    }

    #[test]
    fn back_returns_without_reading_docker_again() {
        let (_d, mut b) = docker_with(browsing_fake());
        let v = view(&mut b);
        let id = id_of(&v, "pgdata");
        b.handle(Command::SetFilter { text: "pg".into() }).unwrap();
        b.handle(Command::Inspect {
            id: Some(id.clone()),
        })
        .unwrap();
        let reads = b.session.dock.job.spawned;
        look(&mut b, &id).unwrap();
        let v = listed(&mut b);
        assert_eq!(v.filter, "", "the browser has its own filter");
        b.handle(Command::SetFilter { text: "txt".into() }).unwrap();
        assert_eq!(names(&shown(&mut b)), ["b.txt", "a.txt"]);
        b.handle(Command::BrowseBack).unwrap();
        let snap = b.snapshot();
        assert!(snap.browse.is_none());
        let v = snap.docker.unwrap();
        assert_eq!(b.session.dock.job.spawned, reads);
        assert_eq!(
            (v.filter.as_str(), v.detail.map(|d| d.id)),
            ("pg", Some(id))
        );
    }

    #[test]
    fn another_page_closes_the_browser() {
        for page in [PageName::Explorer, PageName::Docker] {
            let (_d, mut b) = inside();
            b.handle(Command::Show { page }).unwrap();
            assert!(b.snapshot().browse.is_none(), "{page:?}");
        }
    }

    #[test]
    fn nothing_can_be_marked_or_reviewed_from_the_browser() {
        let (_d, mut b) = docker_with(browsing_fake());
        let v = view(&mut b);
        let (volume, old) = (id_of(&v, "pgdata"), id_of(&v, "old"));
        b.handle(Command::ToggleMark {
            page: "docker".into(),
            id: old.clone(),
        })
        .unwrap();
        look(&mut b, &volume).unwrap();
        let marks = b.session.tool_marks.clone();
        assert!(
            b.handle(Command::ToggleMark {
                page: "docker".into(),
                id: old
            })
            .is_err()
        );
        assert!(matches!(
            b.handle(Command::OpenReview),
            Err(CommandError::Refused(_))
        ));
        assert!(b.session.dialog.is_none());
        assert_eq!(b.session.tool_marks, marks);
    }

    #[test]
    fn sort_by_header_and_again_reverses() {
        let (_d, mut b) = inside();
        let by = |b: &mut Bridge, by| b.handle(Command::SetSort { by });
        by(&mut b, SortKey::Size).unwrap();
        let v = shown(&mut b);
        assert!(v.reversed);
        assert_eq!(names(&v), ["a.txt", "b.txt", "sub"]);
        by(&mut b, SortKey::Name).unwrap();
        let v = shown(&mut b);
        assert_eq!((v.sort, v.reversed), ("name", false));
        assert_eq!(names(&v), ["a.txt", "b.txt", "sub"]);
        by(&mut b, SortKey::Modified).unwrap();
        assert_eq!(names(&shown(&mut b)), ["a.txt", "b.txt", "sub"]);
        assert!(matches!(
            by(&mut b, SortKey::Frees),
            Err(CommandError::Refused(_))
        ));
    }

    #[test]
    fn an_image_without_a_shell_says_why() {
        let (_d, mut b) = docker_with(browsing_fake());
        let id = id_of(&view(&mut b), "web:latest");
        look(&mut b, &id).unwrap();
        let v = listed(&mut b);
        assert!(v.error.unwrap().contains("no shell"));
        assert!(v.entries.is_empty() && v.empty.is_none());
    }

    #[test]
    fn docker_stopping_while_inside_says_why() {
        let (_d, mut b) = inside();
        b.session.runner =
            Arc::new(FakeRunner::new(&["docker"]).answering(&[("context inspect", CONTEXT)]));
        b.session.reload_docker();
        for _ in 0..24_000 {
            if shown(&mut b).error.is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no reason shown");
    }

    #[test]
    fn file_names_are_cleaned() {
        let (_d, mut b) = inside();
        let sub = entry(&shown(&mut b), "sub");
        to(&mut b, &sub).unwrap();
        let v = listed(&mut b);
        assert_eq!(v.entries[0].name, "inner\u{fffd}.txt");
    }
}
