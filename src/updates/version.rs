//! Comparing version strings: dotted numbers first, then text.

use std::cmp::Ordering;

/// Is `a` newer than `b`?
pub fn version_gt(a: &str, b: &str) -> bool {
    parts(a).cmp(&parts(b)) == Ordering::Greater
}

/// Numbers and words of a version, without trailing zeros (`1.2.0` is `1.2`).
fn parts(v: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = v
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(|p| {
            let digits = p.find(|c: char| !c.is_ascii_digit()).unwrap_or(p.len());
            let number = p[..digits].parse().unwrap_or(0);
            (number, p[digits..].to_ascii_lowercase())
        })
        .collect();
    while out.last().is_some_and(|(n, w)| *n == 0 && w.is_empty()) {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically() {
        assert!(version_gt("1.10", "1.9"));
        assert!(version_gt("2.0", "1.99.99"));
        assert!(version_gt("1.2.1", "1.2"));
        assert!(!version_gt("1.2.0", "1.2"));
        assert!(!version_gt("1.9", "1.10"));
        assert!(version_gt("1.0b", "1.0a"));
        assert!(version_gt("3.1,450", "3.1,449"));
        assert!(!version_gt("", ""));
    }
}
