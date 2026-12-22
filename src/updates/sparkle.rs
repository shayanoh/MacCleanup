//! An app's own Sparkle feed. An approximation: only Sparkle knows its
//! channels and rollouts fully, so the page says an update *may* exist.

use quick_xml::XmlVersion;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

use super::fetch::Fetcher;
use super::version::version_gt;
use super::{Source, Status};
use crate::catalog::apps::AppBundle;

/// The app's feed address and build number, from its `Info.plist`.
pub fn feed_of(app: &AppBundle) -> Option<(String, String)> {
    let info = plist::Value::from_file(app.path.join("Contents/Info.plist")).ok()?;
    let info = info.as_dictionary()?;
    let text = |k: &str| info.get(k)?.as_string().map(str::to_string);
    Some((
        text("SUFeedURL")?,
        text("CFBundleVersion").unwrap_or_default(),
    ))
}

pub fn sparkle(app: &AppBundle, macos: &str, f: &dyn Fetcher) -> Status {
    let Some((url, build)) = feed_of(app) else {
        return Status::NotChecked("it names no feed".into());
    };
    if build.is_empty() {
        return Status::NotChecked("it states no build number".into());
    }
    if !url.starts_with("https://") {
        return Status::NotChecked("its feed is not HTTPS".into());
    }
    let body = match f.get(&url) {
        Ok((200, body)) => body,
        Ok((code, _)) => return Status::NotChecked(format!("its feed answered {code}")),
        Err(why) => return Status::NotChecked(why),
    };
    let Some(items) = std::str::from_utf8(&body).ok().and_then(read_items) else {
        return Status::NotChecked("its feed could not be read".into());
    };
    let best = items
        .into_iter()
        // A link alone is a release too, but not beside downloads or deltas.
        .filter(|i| i.full || (i.link && !i.download && !i.deltas))
        .filter(|i| !i.channel && !i.version.is_empty())
        .filter(|i| i.needs.is_empty() || !version_gt(&i.needs, macos))
        .reduce(|a, b| {
            if version_gt(&b.version, &a.version) {
                b
            } else {
                a
            }
        });
    match best {
        None => Status::NotChecked("its feed has no release for this Mac".into()),
        Some(i) if version_gt(&i.version, &build) => Status::Update {
            newest: if i.short.is_empty() {
                i.version
            } else {
                i.short
            },
            source: Source::Sparkle {
                notes: Some(i.notes).filter(|n| n.starts_with("https://")),
            },
        },
        Some(_) => Status::Current,
    }
}

/// One `<item>` of an appcast.
#[derive(Default)]
struct Item {
    version: String,
    short: String,
    needs: String,
    notes: String,
    channel: bool,
    /// Has a whole download for a Mac.
    full: bool,
    /// Has some download, for any system.
    download: bool,
    link: bool,
    deltas: bool,
}

/// The items of a well-formed feed.
fn read_items(xml: &str) -> Option<Vec<Item>> {
    let mut reader = Reader::from_str(xml);
    let mut items = Vec::new();
    let mut item: Option<Item> = None;
    let mut open: Vec<String> = Vec::new();
    let mut deltas = 0;
    let mut text = String::new();
    loop {
        let event = reader.read_event().ok()?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(e) | Event::Empty(e) => {
                let name = e.name().as_ref().to_string();
                if name == "item" {
                    item = Some(Item::default());
                }
                if name == "sparkle:deltas" && !empty {
                    deltas += 1;
                    if let Some(i) = item.as_mut() {
                        i.deltas = true;
                    }
                }
                if name == "enclosure"
                    && deltas == 0
                    && let Some(i) = item.as_mut()
                {
                    read_enclosure(&e, i)?;
                }
                text.clear();
                if !empty {
                    open.push(name);
                }
            }
            Event::Text(e) => text.push_str(&e.xml_content(XmlVersion::Implicit1_0)),
            Event::CData(e) => text.push_str(&e.xml_content(XmlVersion::Implicit1_0)),
            Event::GeneralRef(e) => {
                let name = e.xml_content(XmlVersion::Implicit1_0);
                text.push_str(resolve_predefined_entity(&name).unwrap_or(""));
            }
            Event::End(_) => {
                let name = open.pop()?;
                if name == "item" {
                    items.extend(item.take());
                } else if name == "sparkle:deltas" {
                    deltas -= 1;
                } else if let Some(i) = item.as_mut() {
                    let value = text.trim().to_string();
                    match name.as_str() {
                        "sparkle:version" => i.version = value,
                        "sparkle:shortVersionString" => i.short = value,
                        "sparkle:minimumSystemVersion" => i.needs = value,
                        "sparkle:releaseNotesLink" => i.notes = value,
                        "sparkle:channel" => i.channel = true,
                        "link" => i.link = true,
                        _ => {}
                    }
                }
                text.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    // A feed cut off half way must not be judged by the part that arrived.
    (open.is_empty() && !items.is_empty()).then_some(items)
}

/// The download of an item, which may carry the version numbers itself.
fn read_enclosure(e: &BytesStart, item: &mut Item) -> Option<()> {
    let (mut version, mut short, mut mac) = (None, None, true);
    for a in e.attributes() {
        let a = a.ok()?;
        let value = a.normalized_value(XmlVersion::Implicit1_0).ok()?;
        match a.key.as_ref() {
            "sparkle:os" => mac = value.starts_with("mac"),
            "sparkle:version" => version = Some(value.into_owned()),
            "sparkle:shortVersionString" => short = Some(value.into_owned()),
            _ => {}
        }
    }
    item.download = true;
    // A build for another system says nothing about this one's version.
    if mac {
        item.full = true;
        item.version = version.unwrap_or_else(|| std::mem::take(&mut item.version));
        item.short = short.unwrap_or_else(|| std::mem::take(&mut item.short));
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::fetch::testing::FakeFetcher;

    const FEED: &[u8] = include_bytes!("../../tests/fixtures/updates/appcast.xml");

    fn app(build: &str, url: &str) -> (tempfile::TempDir, AppBundle) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("X.app");
        std::fs::create_dir_all(path.join("Contents")).unwrap();
        let mut info = plist::Dictionary::new();
        info.insert("SUFeedURL".into(), url.into());
        info.insert("CFBundleVersion".into(), build.into());
        plist::Value::Dictionary(info)
            .to_file_xml(path.join("Contents/Info.plist"))
            .unwrap();
        let app = AppBundle {
            path,
            id: "com.x.app".into(),
            name: "X".into(),
            version: "1.0".into(),
            executable: "x".into(),
            owner: "u".into(),
            last_used: 0,
        };
        (dir, app)
    }

    fn check(build: &str, macos: &str, body: &[u8]) -> Status {
        let (_d, app) = app(build, "https://x/appcast.xml");
        sparkle(
            &app,
            macos,
            &FakeFetcher::default().answering("appcast", 200, body),
        )
    }

    fn newest(s: Status) -> String {
        match s {
            Status::Update { newest, .. } => newest,
            other => panic!("{other:?}"),
        }
    }

    /// Covers: newest eligible item wins, beta and delta-only items are
    /// ignored, and a release needing a newer macOS is ignored.
    #[test]
    fn newest_eligible_item_wins() {
        let got = check("100", "15.6", FEED);
        assert_eq!(
            got,
            Status::Update {
                newest: "3.0".into(),
                source: Source::Sparkle {
                    notes: Some("https://x/notes?a=1&b=2".into())
                }
            }
        );
        assert_eq!(newest(check("100", "99.1", FEED)), "8.0");
        assert_eq!(check("300", "15.6", FEED), Status::Current);
    }

    #[test]
    fn http_feed_not_checked() {
        let (_d, app) = app("1", "http://x/appcast.xml");
        let f = FakeFetcher::default().answering("appcast", 200, FEED);
        assert!(matches!(sparkle(&app, "15.6", &f), Status::NotChecked(_)));
        assert!(f.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn garbage_and_non_utf8_feed_not_checked() {
        for body in [
            &b"not a feed"[..],
            &[0xff, 0xfe, 0x00][..],
            b"<rss><item>",
            b"",
        ] {
            assert!(
                matches!(check("1", "15.6", body), Status::NotChecked(_)),
                "{body:?}"
            );
        }
    }

    fn feed(items: &str) -> Vec<u8> {
        format!("<rss><channel>{items}</channel></rss>").into_bytes()
    }

    #[test]
    fn other_systems_and_delta_only_items_are_not_offered() {
        let old = r#"<item><enclosure url="u" sparkle:version="100"/></item>"#;
        let windows_beside = r#"<item><enclosure url="m" sparkle:version="100"/><enclosure url="w" sparkle:os="windows" sparkle:version="900"/></item>"#;
        let windows_with_link = r#"<item><link>https://x</link><enclosure url="w" sparkle:version="900" sparkle:os="windows"/></item>"#;
        let deltas_with_link = r#"<item><link>https://x</link><sparkle:version>900</sparkle:version><sparkle:deltas><enclosure url="d"/></sparkle:deltas></item>"#;
        for extra in [windows_beside, windows_with_link, deltas_with_link] {
            let body = feed(&format!("{old}{extra}"));
            assert_eq!(check("100", "15.6", &body), Status::Current, "{extra}");
        }
        // Without a build number there is nothing to compare with.
        assert!(matches!(
            check("", "15.6", &feed(old)),
            Status::NotChecked(_)
        ));
    }
}
