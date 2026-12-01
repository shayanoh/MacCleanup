//! The session is shared by both front ends, so it may not know about either.

use std::path::Path;

const BANNED: &[&str] = &[
    "ratatui",
    "tauri",
    "crate::ui",
    "crate::input",
    "crate::glyphs",
    "crate::anim",
    "crate::app",
];

fn check(dir: &Path, seen: &mut usize, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).expect("src/session must exist") {
        let path = entry.unwrap().path();
        if path.is_dir() {
            check(&path, seen, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            *seen += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            for (n, line) in text.lines().enumerate() {
                // `use crate::{app, ..}` would slip past a plain path check.
                let grouped = line.trim_start().starts_with("use crate::{")
                    && ["app", "ui", "input", "glyphs", "anim"]
                        .iter()
                        .any(|m| line.split(['{', ',', '}', ' ', ':']).any(|w| w == *m));
                if grouped || BANNED.iter().any(|b| line.contains(b)) {
                    found.push(format!("{}:{}: {}", path.display(), n + 1, line.trim()));
                }
            }
        }
    }
}

#[test]
fn the_session_uses_no_front_end_code() {
    // The bridge sits between the session and a page, so it follows the same rule.
    for sub in ["src/session", "src/bridge"] {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(sub);
        let (mut seen, mut found) = (0, Vec::new());
        check(&dir, &mut seen, &mut found);
        assert!(seen > 0, "no {sub} sources were checked");
        assert!(found.is_empty(), "{}", found.join("\n"));
    }
}
