use crate::usage::Usage;

const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

/// How a front end writes a size, so one figure reads one way on its page.
pub type SizeWords = fn(u64) -> String;

/// Decimal sizes (1 GB = 1,000,000,000 bytes), matching Finder and Docker.
pub fn human_size(bytes: u64) -> String {
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 999.95 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// "5m 02s": a time span for a progress readout.
pub fn duration(d: std::time::Duration) -> String {
    let s = d.as_secs();
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m {:02}s", s / 60, s % 60),
        _ => format!("{}h {:02}m", s / 3600, (s % 3600) / 60),
    }
}

/// "1.5 KB (4.1 KB on disk)": the logical size with what it takes on disk.
pub fn both(size: u64, disk: u64) -> String {
    format!("{} ({} on disk)", human_size(size), human_size(disk))
}

/// Seconds since the Unix epoch, now.
pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// How long before `now` a time was: "today", "3d ago", "5w ago", "3mo ago",
/// "2y ago"; "-" when the time is unknown (0). A time in the future is "today".
pub fn ago(now: i64, then: i64) -> String {
    if then <= 0 {
        return "-".to_string();
    }
    let days = (now - then).max(0) / 86_400;
    match days {
        0 => "today".to_string(),
        1..=13 => format!("{days}d ago"),
        14..=59 => format!("{}w ago", days / 7),
        60..=729 => format!("{}mo ago", days / 30),
        _ => format!("{}y ago", days / 365),
    }
}

/// `2026-10-23` for a Unix time (UTC); "-" when unknown (0 or less).
pub fn date(secs: i64) -> String {
    if secs <= 0 {
        return "-".to_string();
    }
    // Howard Hinnant's civil-from-days.
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn both_usage(u: Usage) -> String {
    both(u.size, u.disk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_naturally() {
        let d = |s| duration(std::time::Duration::from_secs(s));
        assert_eq!(d(0), "0s");
        assert_eq!(d(7), "7s");
        assert_eq!(d(59), "59s");
        assert_eq!(d(60), "1m 00s");
        assert_eq!(d(302), "5m 02s");
        assert_eq!(d(3599), "59m 59s");
        assert_eq!(d(3600), "1h 00m");
        assert_eq!(d(7384), "2h 03m");
    }

    #[test]
    fn human_size_cases() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(999), "999 B");
        assert_eq!(human_size(1000), "1.0 KB");
        assert_eq!(human_size(1_500_000), "1.5 MB");
        assert_eq!(human_size(21_000_000_000), "21.0 GB");
    }

    #[test]
    fn both_shows_size_and_on_disk() {
        assert_eq!(both(1500, 4096), "1.5 KB (4.1 KB on disk)");
        assert_eq!(both(0, 0), "0 B (0 B on disk)");
    }

    #[test]
    fn date_formats_utc_days() {
        assert_eq!(date(0), "-");
        assert_eq!(date(-5), "-");
        assert_eq!(date(1), "1970-01-01");
        assert_eq!(date(1_792_767_623), "2026-10-23");
        assert_eq!(date(951_782_400), "2000-02-29", "a leap day");
    }

    #[test]
    fn ago_buckets() {
        let now = 1_800_000_000;
        let day = 86_400;
        assert_eq!(ago(now, 0), "-");
        assert_eq!(ago(now, now - 3600), "today");
        assert_eq!(
            ago(now, now + 500),
            "today",
            "a future time is not negative"
        );
        assert_eq!(ago(now, now - 3 * day), "3d ago");
        assert_eq!(ago(now, now - 40 * day), "5w ago");
        assert_eq!(ago(now, now - 100 * day), "3mo ago");
        assert_eq!(ago(now, now - 800 * day), "2y ago");
    }
}
