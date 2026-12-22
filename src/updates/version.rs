//! Comparing version strings: dotted numbers first, then text.

use std::cmp::Ordering;

/// Is `a` newer than `b`?
pub fn version_gt(a: &str, b: &str) -> bool {
    let (a, b) = (parts(a), parts(b));
    let at = |v: &[Part], i: usize| v.get(i).cloned().unwrap_or(END);
    (0..a.len().max(b.len()))
        .map(|i| at(&a, i).cmp(&at(&b, i)))
        .find(|o| *o != Ordering::Equal)
        == Some(Ordering::Greater)
}

/// A number, where it stands against the plain release, and its letters.
type Part = (u64, u8, String);

/// What a version that has no more parts counts as: `1.2` is `1.2.0`.
const END: Part = (0, 1, String::new());

fn parts(v: &str) -> Vec<Part> {
    v.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(|p| {
            let digits = p.find(|c: char| !c.is_ascii_digit()).unwrap_or(p.len());
            let number = p[..digits].parse().unwrap_or(0);
            let word = p[digits..].to_ascii_lowercase();
            // `rc1`, `beta`, `b2` come before the release; `1.1.1a` after it.
            let early = ["alpha", "beta", "rc", "pre", "dev"]
                .iter()
                .any(|w| word.starts_with(w))
                || word
                    .strip_prefix(['a', 'b'])
                    .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()));
            let rank = match word.as_str() {
                "" => 1,
                _ if early => 0,
                _ => 2,
            };
            (number, rank, word)
        })
        .collect()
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

    #[test]
    fn a_pre_release_comes_before_its_release() {
        for (old, new) in [
            ("2.0rc1", "2.0"),
            ("2.0b1", "2.0"),
            ("2.0-beta", "2.0"),
            ("2.0", "2.0.1"),
        ] {
            assert!(version_gt(new, old), "{new} > {old}");
            assert!(!version_gt(old, new), "{old} > {new}");
        }
        // A letter that is no pre-release mark is a later fix.
        assert!(version_gt("1.1.1a", "1.1.1"));
    }
}
