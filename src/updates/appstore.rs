//! The Mac App Store's newest version of an app, from Apple's public lookup.

use super::fetch::Fetcher;
use super::version::version_gt;
use super::{Source, Status};
use crate::catalog::apps::AppBundle;

/// Was this app installed from the App Store?
pub fn from_app_store(app: &AppBundle) -> bool {
    app.path.join("Contents/_MASReceipt").is_dir()
}

/// Look the app up in `region`, then the US, first among Mac apps and then
/// among iPad apps that run on a Mac.
pub fn app_store(app: &AppBundle, region: &str, f: &dyn Fetcher) -> Status {
    let plain = |s: &str, extra: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
    };
    if !plain(&app.id, ".-_") || !plain(region, "") {
        return Status::NotChecked("its id cannot be looked up".into());
    }
    let mut regions = vec![region];
    if region != "US" {
        regions.push("US");
    }
    for entity in ["desktopSoftware", "macSoftware"] {
        for country in &regions {
            let url = format!(
                "https://itunes.apple.com/lookup?bundleId={}&entity={entity}&country={country}",
                app.id
            );
            let body = match f.get(&url) {
                Ok((200, body)) => body,
                Ok((code, _)) => return Status::NotChecked(format!("Apple answered {code}")),
                Err(why) => return Status::NotChecked(why),
            };
            let Ok(json) = serde_json::from_slice::<serde_json::Value>(&body) else {
                return Status::NotChecked("Apple's answer could not be read".into());
            };
            let found = &json["results"][0];
            if let (Some(newest), Some(id)) = (found["version"].as_str(), found["trackId"].as_u64())
            {
                return if version_gt(newest, &app.version) {
                    Status::Update {
                        newest: newest.to_string(),
                        source: Source::AppStore {
                            url: format!("macappstore://apps.apple.com/app/id{id}"),
                        },
                    }
                } else {
                    Status::Current
                };
            }
        }
    }
    Status::NotChecked("not found in the App Store".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::fetch::testing::FakeFetcher;

    pub fn app(version: &str) -> AppBundle {
        AppBundle {
            path: "/Applications/X.app".into(),
            id: "com.x.app".into(),
            name: "X".into(),
            version: version.into(),
            executable: "/Applications/X.app/Contents/MacOS/X".into(),
            owner: "u".into(),
            last_used: 0,
        }
    }

    const FOUND: &[u8] = br#"{"resultCount":1,"results":[{"version":"2.0","trackId":42}]}"#;
    const NONE: &[u8] = br#"{"resultCount":0,"results":[]}"#;

    #[test]
    fn finds_newer_version() {
        let f = FakeFetcher::default().answering("country=DE", 200, FOUND);
        assert_eq!(
            app_store(&app("1.0"), "DE", &f),
            Status::Update {
                newest: "2.0".into(),
                source: Source::AppStore {
                    url: "macappstore://apps.apple.com/app/id42".into()
                }
            }
        );
        assert_eq!(app_store(&app("2.0"), "DE", &f), Status::Current);
    }

    #[test]
    fn falls_back_to_second_region() {
        let f = FakeFetcher::default()
            .answering("country=DE", 200, NONE)
            .answering("country=US", 200, FOUND);
        assert!(matches!(
            app_store(&app("1.0"), "DE", &f),
            Status::Update { .. }
        ));
    }

    #[test]
    fn not_found_is_not_checked() {
        let f = FakeFetcher::default().answering("itunes", 200, NONE);
        assert!(matches!(
            app_store(&app("1.0"), "US", &f),
            Status::NotChecked(_)
        ));
        let asked = f.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 2, "one per kind of app, US once: {asked:?}");
        let mut odd = app("1.0");
        odd.id = "com.x&country=zz".into();
        assert!(matches!(app_store(&odd, "US", &f), Status::NotChecked(_)));
        assert_eq!(f.asked.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_failing_or_garbled_answer_is_not_checked() {
        for f in [
            FakeFetcher::default(),
            FakeFetcher::default().answering("itunes", 500, FOUND),
            FakeFetcher::default().answering("itunes", 200, b"<html>"),
        ] {
            assert!(matches!(
                app_store(&app("1.0"), "US", &f),
                Status::NotChecked(_)
            ));
        }
    }
}
