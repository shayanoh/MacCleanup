//! Ids of crash-reporting, updater and installer SDKs that many unrelated
//! apps embed. Data under such an id may still be used by software we did not
//! see, so the Leftovers page lists it but never marks it in bulk.

/// Ids matched whole or as a prefix before a dot (`io.sentry.data`), never as
/// a plain substring.
pub const SHARED_SDK_IDS: &[&str] = &[
    "com.crashlytics",
    "com.install4j",
    "io.sentry",
    "com.segment",
    "org.sparkle-project",
    "com.google.SoftwareUpdate",
    "com.google.Keystone",
];

/// What the details pane says about such a group.
pub const SHARED_SDK_NOTE: &str = "shared SDK data other software may use";

/// Is this id one of [`SHARED_SDK_IDS`] or a child of one? Case-insensitive,
/// anchored at both ends: `com.crashlytics2` is not a match.
pub fn shared_sdk(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    SHARED_SDK_IDS.iter().any(|e| {
        let e = e.to_ascii_lowercase();
        id == e || id.strip_prefix(&e).is_some_and(|r| r.starts_with('.'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listed_ids_and_their_children_match() {
        for id in [
            "com.crashlytics",
            "com.crashlytics.data",
            "io.sentry.cocoa",
            "com.Google.keystone",
        ] {
            assert!(shared_sdk(id), "{id}");
        }
    }

    #[test]
    fn lookalike_id_not_matched() {
        for id in [
            "com.crashlytics2",
            "com.crashlyticsx.data",
            "io.sentryx",
            "com.google",
            "org.sparkle",
        ] {
            assert!(!shared_sdk(id), "{id}");
        }
    }
}
