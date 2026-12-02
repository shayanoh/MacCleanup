//! What the Docker page says about its lines, sections and items: the figures,
//! tags, safety and details both front ends draw. No colours, glyphs or
//! widths here.

use std::collections::BTreeSet;

use crate::docker::analysis::{Analysis, ItemFacts, ItemKind, Refusal, frees_of_set};
use crate::docker::model::*;
use crate::docker::state::DockerState;
use crate::docker::view::{DKind, DLine, DSection};
use crate::fmt::{ago, date, human_size};
use crate::safety::Safety;

pub fn safety_of(f: &ItemFacts) -> Safety {
    match f.kind {
        ItemKind::CacheRecord => Safety::Safe,
        ItemKind::Image if f.dangling => Safety::Safe,
        _ => Safety::Caution,
    }
}

/// `(image id, layer number)` of a layer line's key.
pub fn layer_ref(key: &str) -> Option<(&str, usize)> {
    let (image, n) = key.strip_prefix("layer:")?.rsplit_once(':')?;
    Some((image, n.parse().ok()?))
}

pub fn state_word(s: ContainerState) -> &'static str {
    match s {
        ContainerState::Running => "running",
        ContainerState::Stopped => "stopped",
        ContainerState::Other => "paused",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionFigures {
    /// Items, not counting the containers under images.
    pub count: usize,
    pub size: u64,
    pub marked: usize,
    /// What the section's marks free; `None` with nothing marked, or before
    /// Docker was read.
    pub frees: Option<u64>,
}

pub fn section_figures(
    dock: &DockerState,
    marked: &BTreeSet<ItemId>,
    sec: DSection,
) -> SectionFigures {
    let kinds: &[&str] = match sec {
        DSection::VmDisk => &["vm:"],
        DSection::Images => &["image:", "container:"],
        DSection::Volumes => &["volume:"],
        DSection::BuildCache => &["cache:"],
    };
    let marked: BTreeSet<ItemId> = marked
        .iter()
        .filter(|id| kinds.iter().any(|k| id.starts_with(k)))
        .cloned()
        .collect();
    let mine: Vec<&ItemFacts> = dock
        .analysis
        .items
        .values()
        .filter(|f| match sec {
            DSection::VmDisk => f.kind == ItemKind::VmTrim,
            DSection::Images => matches!(f.kind, ItemKind::Image | ItemKind::Container),
            DSection::Volumes => f.kind == ItemKind::Volume,
            DSection::BuildCache => f.kind == ItemKind::CacheRecord,
        })
        .collect();
    let frees = match (dock.data(), dock.layers()) {
        (Some(d), Some(l)) if !marked.is_empty() => {
            Some(frees_of_set(&dock.analysis, d, l, &marked))
        }
        _ => None,
    };
    SectionFigures {
        count: mine
            .iter()
            .filter(|f| f.kind != ItemKind::Container)
            .count(),
        size: mine.iter().map(|f| f.size).sum(),
        marked: marked.len(),
        frees,
    }
}

/// For each line, the total its share bar is relative to: the sum of the
/// sizes of the top-level items of its section.
pub fn share_totals(lines: &[DLine], a: &Analysis) -> Vec<u64> {
    let mut out = vec![0u64; lines.len()];
    let mut from = 0;
    for i in 0..=lines.len() {
        let boundary = i == lines.len() || matches!(lines[i].kind, DKind::Section(_));
        if boundary {
            let total: u64 = (from..i)
                .filter(|&j| lines[j].depth == 1)
                .filter_map(|j| a.items.get(&lines[j].key))
                .map(|f| f.size)
                .sum();
            out[from..i].fill(total);
            from = i;
        }
    }
    out
}

/// Line indexes of the top-level items with a size in the section whose band
/// is at `section_at`: what the graph draws.
pub fn graph_lines(lines: &[DLine], a: &Analysis, section_at: usize) -> Vec<usize> {
    (section_at + 1..lines.len())
        .take_while(|&i| lines[i].depth > 0)
        .filter(|&i| lines[i].depth == 1)
        .filter(|&i| a.items.get(&lines[i].key).is_some_and(|f| f.size > 0))
        .collect()
}

fn image_name(dock: &DockerState, image_id: &str) -> String {
    dock.facts(&format!("image:{image_id}"))
        .map_or_else(|| image_id.to_string(), |f| f.name.clone())
}

fn layer_of<'a>(dock: &'a DockerState, image: &str, n: usize) -> Option<&'a LayerInfo> {
    dock.layers()?.get(image)?.get(n)
}

/// The other images that hold the same layer as `image`'s layer `diff`.
fn layer_shared_with(dock: &DockerState, image: &str, diff: &Option<String>) -> Vec<String> {
    let (Some(diff), Some(all)) = (diff, dock.layers()) else {
        return Vec::new();
    };
    let mut ids: Vec<&String> = all
        .iter()
        .filter(|(id, ls)| {
            id.as_str() != image && ls.iter().any(|l| l.diff_id.as_ref() == Some(diff))
        })
        .map(|(id, _)| id)
        .collect();
    ids.sort();
    ids.into_iter().map(|id| image_name(dock, id)).collect()
}

/// Is layer `n` the biggest of its image (the first one if tied)?
fn is_biggest_layer(dock: &DockerState, image: &str, n: usize) -> bool {
    let Some(layers) = dock.layers().and_then(|l| l.get(image)) else {
        return false;
    };
    let best = layers
        .iter()
        .enumerate()
        .filter(|(_, l)| l.size > 0)
        .max_by_key(|(i, l)| (l.size, std::cmp::Reverse(*i)))
        .map(|(i, _)| i);
    best == Some(n)
}

/// What a line's Frees column says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowFrees {
    None,
    /// A layer other images hold too.
    Shared,
    Exact(u64),
    /// A trim can give back at most the gap.
    AtMost(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowFacts {
    pub label: String,
    pub tags: Vec<&'static str>,
    pub size: Option<u64>,
    pub frees: RowFrees,
    /// The time, and whether it was worked out from containers.
    pub last_used: Option<(i64, bool)>,
    pub created: Option<i64>,
    pub safety: Safety,
    /// Docker would refuse to remove it (or it is a layer).
    pub refused: bool,
    pub markable: bool,
    pub is_layer: bool,
}

/// What an item or layer line shows; `None` for a section band.
pub fn row_facts(dock: &DockerState, line: &DLine) -> Option<RowFacts> {
    if matches!(line.kind, DKind::Section(_)) {
        return None;
    }
    if let DKind::Layer(n) = line.kind {
        let (image, _) = layer_ref(&line.key).unwrap_or(("", n));
        let layer = layer_of(dock, image, n);
        let shared = layer.is_some_and(|l| !layer_shared_with(dock, image, &l.diff_id).is_empty());
        let size = layer.map_or(0, |l| l.size);
        let mut tags = Vec::new();
        if shared {
            tags.push("shared");
        }
        if is_biggest_layer(dock, image, n) {
            tags.push("biggest");
        }
        return Some(RowFacts {
            label: layer.map_or_else(String::new, |l| tidy_command(&l.command)),
            tags,
            size: Some(size),
            frees: if size == 0 {
                RowFrees::None
            } else if shared {
                RowFrees::Shared
            } else {
                RowFrees::Exact(size)
            },
            last_used: None,
            created: layer.map(|l| l.created),
            safety: Safety::Safe,
            refused: true,
            markable: false,
            is_layer: true,
        });
    }
    let Some(f) = dock.facts(&line.key) else {
        return Some(RowFacts {
            label: line.key.clone(),
            tags: Vec::new(),
            size: None,
            frees: RowFrees::None,
            last_used: None,
            created: None,
            safety: Safety::Caution,
            refused: false,
            markable: false,
            is_layer: false,
        });
    };
    let mut tags = Vec::new();
    match f.kind {
        ItemKind::Image => {
            if f.dangling {
                tags.push("dangling");
            } else if f.unused {
                tags.push("unused");
            }
        }
        ItemKind::Container => {
            let state = dock.data().and_then(|d| {
                d.containers
                    .iter()
                    .find(|x| format!("container:{}", x.id) == line.key)
                    .map(|x| x.state)
            });
            tags.push(state.map_or("paused", state_word));
        }
        ItemKind::Volume => {
            if f.unused {
                tags.push("unused");
            }
        }
        ItemKind::CacheRecord => {
            if f.removable == Err(Refusal::CacheInUse) {
                tags.push("in use");
            }
        }
        ItemKind::VmTrim => {}
    }
    Some(RowFacts {
        label: if f.kind == ItemKind::CacheRecord {
            tidy_command(&f.name)
        } else {
            f.name.clone()
        },
        tags,
        size: (f.kind != ItemKind::Container).then_some(f.size),
        frees: match f.kind {
            ItemKind::Container => RowFrees::None,
            ItemKind::VmTrim => RowFrees::AtMost(f.frees_alone),
            _ => RowFrees::Exact(f.frees_alone),
        },
        last_used: Some((f.last_used, f.last_used_is_proxy)),
        created: Some(f.created),
        safety: safety_of(f),
        refused: f.removable.is_err(),
        markable: true,
        is_layer: false,
    })
}

/// One piece of a line's details. A front end styles and wraps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detail {
    Title {
        name: String,
        safety: Safety,
    },
    Heading(String),
    /// A path or id: cut from the start when too long.
    Id(String),
    Text(String),
    Dim(String),
    Warn(String),
    Good(String),
    Bad(String),
    /// What everything marked frees.
    Marked(String),
    /// The stopped containers that must be removed first.
    Needs(Vec<String>),
    /// A section band: what marking it does.
    SectionHint,
    Blank,
}

/// How a front end writes a size, so one figure reads one way on its page.
pub type SizeWords = fn(u64) -> String;

/// Everything the details pane says about `line`. `dot` separates facts on
/// one line, `ellipsis` stands for a figure not worked out.
pub fn details(
    dock: &DockerState,
    marked: &BTreeSet<ItemId>,
    line: &DLine,
    now: i64,
    dot: &str,
    ellipsis: &str,
    size: SizeWords,
) -> Vec<Detail> {
    use Detail::*;
    let mut out = Vec::new();
    match line.kind {
        DKind::Section(_) => return vec![SectionHint],
        DKind::Layer(n) => {
            let Some((image, _)) = layer_ref(&line.key) else {
                return out;
            };
            let Some(l) = layer_of(dock, image, n) else {
                return out;
            };
            out.push(Heading(format!(
                "layer {} of {}",
                n + 1,
                image_name(dock, image)
            )));
            out.push(Text(l.command.clone()));
            out.push(Blank);
            out.push(Text(format!(
                "size {} {dot} created {}",
                size(l.size),
                date(l.created)
            )));
            let with = layer_shared_with(dock, image, &l.diff_id);
            if l.size == 0 {
                out.push(Dim("an empty step: it adds no data".to_string()));
            } else if with.is_empty() {
                out.push(Text(
                    "only in this image: removing the image frees it".to_string(),
                ));
            } else {
                out.push(Warn(format!(
                    "also in: {} (stays while they stay)",
                    with.join(", ")
                )));
            }
            return out;
        }
        _ => {}
    }
    let Some(f) = dock.facts(&line.key) else {
        return vec![Dim(line.key.clone())];
    };
    out.push(Title {
        name: f.name.clone(),
        safety: safety_of(f),
    });
    if f.kind != ItemKind::CacheRecord {
        out.push(Id(line.key.clone()));
    }
    let data = dock.data();
    let holders: Vec<String> = f
        .holders
        .iter()
        .filter_map(|id| {
            let c = data?
                .containers
                .iter()
                .find(|c| format!("container:{}", c.id) == *id)?;
            Some(format!("{} ({})", c.name, state_word(c.state)))
        })
        .collect();
    let last_used = |out: &mut Vec<Detail>| {
        let when = ago(now, f.last_used);
        out.push(Text(if !f.last_used_is_proxy {
            format!("last used: {when}")
        } else if f.holders.is_empty() {
            format!(
                "last used: not recorded; never used by a container (created {})",
                ago(now, f.created)
            )
        } else {
            format!("last used: {when} (worked out from its containers)")
        }));
    };
    match f.kind {
        ItemKind::Image => {
            let tags = data
                .and_then(|d| {
                    d.images
                        .iter()
                        .find(|i| format!("image:{}", i.id) == line.key)
                })
                .map(|i| i.tags.clone())
                .unwrap_or_default();
            out.push(Text(if tags.is_empty() {
                "no tags (dangling)".to_string()
            } else {
                format!("tags: {}", tags.join(", "))
            }));
            out.push(Text(format!(
                "created {} ({})",
                date(f.created),
                ago(now, f.created)
            )));
            last_used(&mut out);
            out.push(Dim("comes back: pull it again, or rebuild it".to_string()));
            out.push(Blank);
            out.push(Good(format!(
                "frees now {} {dot} kept by other images {}",
                size(f.frees_alone),
                size(f.kept_by_others)
            )));
            if f.approximate {
                out.push(Warn(
                    "layer information is incomplete: shared figures are a guess".to_string(),
                ));
            }
            let image_id = line.key.strip_prefix("image:").unwrap_or(&line.key);
            if let Some(ls) = dock.layers().and_then(|l| l.get(image_id))
                && !ls.is_empty()
            {
                let big = ls.iter().max_by_key(|l| l.size);
                out.push(Text(format!(
                    "layers: {} {dot} biggest {}",
                    ls.len(),
                    big.map_or_else(
                        || "-".to_string(),
                        |b| format!("{} ({})", size(b.size), tidy_command(&b.command))
                    )
                )));
            }
        }
        ItemKind::Container => {
            if let Some(c) = data.and_then(|d| {
                d.containers
                    .iter()
                    .find(|c| format!("container:{}", c.id) == line.key)
            }) {
                out.push(Text(format!(
                    "{} {dot} image {}",
                    state_word(c.state),
                    image_name(dock, &c.image_id)
                )));
                out.push(Text(format!(
                    "created {} {dot} started {} {dot} finished {}",
                    date(c.created),
                    date(c.started),
                    date(c.finished)
                )));
                if !c.volumes.is_empty() {
                    out.push(Text(format!("volumes: {}", c.volumes.join(", "))));
                }
            }
        }
        ItemKind::Volume => {
            if let Some(v) = data.and_then(|d| {
                d.volumes
                    .iter()
                    .find(|v| format!("volume:{}", v.name) == line.key)
            }) {
                out.push(Id(v.mountpoint.clone()));
                out.push(Text(format!(
                    "{} {dot} created {}",
                    size(v.size),
                    date(v.created)
                )));
            }
            last_used(&mut out);
            out.push(Text(if holders.is_empty() {
                "used by no container".to_string()
            } else {
                format!("used by: {}", holders.join(", "))
            }));
            out.push(Warn(
                "data in a volume cannot be recovered once it is removed".to_string(),
            ));
        }
        ItemKind::CacheRecord => {
            out.push(Text(f.name.clone()));
            if let Some(r) = data.and_then(|d| {
                d.cache
                    .iter()
                    .find(|r| format!("cache:{}", r.id) == line.key)
            }) {
                out.push(Blank);
                out.push(Text(format!(
                    "{} {dot} used {} times {dot} {}",
                    r.kind,
                    r.usage_count,
                    if r.shared { "shared" } else { "not shared" }
                )));
                out.push(Text(format!(
                    "created {} {dot} last used {}",
                    date(f.created),
                    ago(now, f.last_used)
                )));
                let children = data
                    .map(|d| {
                        d.cache
                            .iter()
                            .filter(|c| c.parents.first() == Some(&r.id))
                            .count()
                    })
                    .unwrap_or(0);
                if !r.parents.is_empty() || children > 0 {
                    out.push(Text(format!(
                        "built on {} earlier step(s); {children} later step(s) build on it",
                        r.parents.len()
                    )));
                }
            }
        }
        ItemKind::VmTrim => {
            out.push(Text(
                "Runs fstrim inside Docker's VM so space freed by deleting things goes back to the Mac. It runs by itself after every Docker removal, and you can run it alone here."
                    .to_string(),
            ));
            out.push(Blank);
            out.push(Text(format!(
                "Docker.raw takes {} on this Mac; Docker uses {} inside it.",
                size(f.size),
                size(data.map_or(0, |d| d.in_use()))
            )));
            out.push(Good(format!(
                "At most {} can come back.",
                size(f.frees_alone)
            )));
            out.push(Dim(
                "It may give back less (or nothing) when nothing was freed in Docker since the last trim."
                    .to_string(),
            ));
        }
    }
    if f.kind == ItemKind::Image && !holders.is_empty() {
        out.push(Blank);
        out.push(Heading("used by:".to_string()));
        out.extend(holders.iter().map(|u| Text(format!("  {u}"))));
    }
    if !f.needs.is_empty() && f.removable.is_ok() {
        out.push(Needs(
            f.needs
                .iter()
                .map(|id| {
                    dock.facts(id)
                        .map_or_else(|| id.clone(), |c| c.name.clone())
                })
                .collect(),
        ));
    }
    match &f.removable {
        Err(Refusal::Running(names)) => out.push(Bad(format!(
            "cannot be removed: used by running container(s) {}",
            names.join(", ")
        ))),
        Err(Refusal::CacheInUse) => out.push(Bad(
            "cannot be removed: a build is using it right now".to_string(),
        )),
        Ok(()) => {}
    }
    if !marked.is_empty() {
        let frees = match (data, dock.layers()) {
            (Some(d), Some(l)) => size(frees_of_set(&dock.analysis, d, l, marked)),
            _ => ellipsis.to_string(),
        };
        out.push(Blank);
        out.push(Marked(format!(
            "with everything you marked: frees {frees} in Docker"
        )));
    }
    out
}

/// Counts and sizes of everything read.
pub fn totals_text(d: &DockerData, dot: &str) -> String {
    format!(
        "{} images {dot} {} volumes {dot} {} cache records {dot} {} in use inside Docker",
        d.images.len(),
        d.volumes.len(),
        d.cache.len(),
        human_size(d.in_use())
    )
}

/// What `Docker.raw` takes on the Mac against what Docker uses inside it.
pub fn vm_text(d: &DockerData, size: SizeWords) -> Option<String> {
    let raw = d.vm_allocated?;
    let used = d.in_use();
    let mut text = format!(
        "VM disk {} on disk, {} in use inside",
        size(raw),
        size(used)
    );
    if raw > used {
        text.push_str(&format!(" ({} not given back)", size(raw - used)));
    }
    Some(text)
}

/// Why the list has no lines.
pub fn empty_reason(dock: &DockerState, filtering: bool, ellipsis: &str) -> String {
    if let Some(e) = &dock.error {
        e.message()
    } else if filtering {
        "(nothing matches the filter)".to_string()
    } else if dock.job.pending || !dock.read_once {
        format!("(reading Docker{ellipsis})")
    } else {
        "(Docker holds nothing)".to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::docker::analysis::{TRIM_ITEM, analyse};
    use crate::docker::cli::{DockerCli, Loaded};
    use crate::docker::state::DockerState;
    use crate::docker::testdata::*;
    use crate::docker::view::{DKind, DLine, DSection};
    use crate::safety::Safety;

    fn state() -> DockerState {
        let data = DockerData {
            images: vec![
                image("sha256:a", &["web:latest"], 300),
                image("sha256:b", &[], 200),
            ],
            containers: vec![container("c1", "sha256:a", ContainerState::Stopped, &[])],
            volumes: vec![volume("pgdata", 50)],
            cache: vec![record("r1", None, 10, false)],
            vm_allocated: Some(10_000),
            ..Default::default()
        };
        let mut layers = crate::docker::analysis::Layers::new();
        layers.insert(
            "sha256:a".into(),
            vec![layer("base", 100), layer("own", 200)],
        );
        layers.insert(
            "sha256:b".into(),
            vec![layer("base", 100), layer("other", 100)],
        );
        let mut s = DockerState::new();
        s.analysis = analyse(&data, &layers);
        let cli = DockerCli::for_test();
        s.load = Some(crate::docker::state::DockerLoad {
            cli,
            loaded: Loaded { data, layers },
            vm_tools: true,
        });
        s
    }

    fn line(key: &str, kind: DKind, depth: u8) -> DLine {
        DLine {
            depth,
            key: key.to_string(),
            kind,
            open: None,
        }
    }

    #[test]
    fn a_dangling_image_and_a_cache_record_are_safe() {
        let s = state();
        assert_eq!(safety_of(s.facts("image:sha256:b").unwrap()), Safety::Safe);
        assert_eq!(safety_of(s.facts("cache:r1").unwrap()), Safety::Safe);
        assert_eq!(
            safety_of(s.facts("image:sha256:a").unwrap()),
            Safety::Caution
        );
    }

    #[test]
    fn a_shared_layer_says_shared() {
        let s = state();
        let f = row_facts(&s, &line("layer:sha256:a:0", DKind::Layer(0), 2)).unwrap();
        assert_eq!(f.frees, RowFrees::Shared);
        assert!(f.tags.contains(&"shared"));
        assert!(f.is_layer && !f.markable);
        let own = row_facts(&s, &line("layer:sha256:a:1", DKind::Layer(1), 2)).unwrap();
        assert_eq!(own.frees, RowFrees::Exact(200));
        assert_eq!(own.tags, vec!["biggest"]);
    }

    #[test]
    fn a_container_has_no_size_or_frees() {
        let s = state();
        let f = row_facts(&s, &line("container:c1", DKind::Container, 2)).unwrap();
        assert_eq!((f.size, f.frees), (None, RowFrees::None));
        assert_eq!(f.tags, vec!["stopped"]);
    }

    #[test]
    fn the_trim_row_frees_at_most() {
        let s = state();
        let f = row_facts(&s, &line(TRIM_ITEM, DKind::Trim, 1)).unwrap();
        assert!(matches!(f.frees, RowFrees::AtMost(_)));
        assert!(
            row_facts(
                &s,
                &line("section:images", DKind::Section(DSection::Images), 0)
            )
            .is_none()
        );
    }

    #[test]
    fn a_section_counts_no_containers() {
        let s = state();
        let none = section_figures(&s, &BTreeSet::new(), DSection::Images);
        assert_eq!(
            (none.count, none.size, none.marked, none.frees),
            (2, 500, 0, None)
        );
        let marked = BTreeSet::from(["image:sha256:b".to_string(), "volume:pgdata".to_string()]);
        let one = section_figures(&s, &marked, DSection::Images);
        assert_eq!(one.marked, 1);
        assert_eq!(one.frees, Some(100));
    }

    #[test]
    fn an_image_that_needs_containers_gone_names_them_without_a_key() {
        let s = state();
        let d = details(
            &s,
            &BTreeSet::new(),
            &line("image:sha256:a", DKind::Image, 1),
            0,
            "·",
            "…",
            crate::fmt::human_size,
        );
        assert!(d.contains(&Detail::Needs(vec!["c1".to_string()])), "{d:?}");
    }
}
