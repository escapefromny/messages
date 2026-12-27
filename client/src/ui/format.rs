//! Small pure formatting helpers for avatars and local timestamps.

use std::process::Command;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{Hsla, hsla, rgb};

const SHORT_DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const LONG_DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const SHORT_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Parses `#RRGGBB` into a GPUI [`Hsla`], falling back to `fallback`.
pub fn parse_hex_color(raw: &str, fallback: Hsla) -> Hsla {
    let hex = raw.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return fallback;
    }
    let Ok(val) = u32::from_str_radix(hex, 16) else {
        return fallback;
    };
    rgb(val).into()
}

/// Returns 1-2 uppercase initials from a display name, skipping parenthesized nicknames.
pub fn initials(name: &str) -> String {
    let mut chars = name
        .split_whitespace()
        .filter(|w| !w.starts_with('(') && !w.ends_with(')'))
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .map(|c| c.to_ascii_uppercase());
    match (chars.next(), chars.next()) {
        (Some(a), Some(b)) => format!("{a}{b}"),
        (Some(a), None) => a.to_string(),
        _ => "?".to_owned(),
    }
}

/// Contrasting foreground for an arbitrary avatar background.
pub fn avatar_fg(bg: Hsla) -> Hsla {
    if bg.l > 0.62 {
        hsla(0.0, 0.0, 0.12, 1.0)
    } else {
        hsla(0.0, 0.0, 0.98, 1.0)
    }
}

fn local_tz_offset_secs() -> i64 {
    static OFFSET: OnceLock<i64> = OnceLock::new();
    *OFFSET.get_or_init(|| {
        let out = Command::new("date").arg("+%z").output().ok();
        out.and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|s| parse_tz_offset(s.trim()))
            .unwrap_or(0)
    })
}

fn parse_tz_offset(s: &str) -> Option<i64> {
    if s.len() != 5 {
        return None;
    }
    let sign = match s.as_bytes()[0] {
        b'+' => 1_i64,
        b'-' => -1_i64,
        _ => return None,
    };
    let hours: i64 = s[1..3].parse().ok()?;
    let mins: i64 = s[3..5].parse().ok()?;
    Some(sign * (hours * 3600 + mins * 60))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LocalDateTime {
    days: i64,
    year: i64,
    month: u32,
    day: u32,
    weekday: usize,
    hour: u32,
    minute: u32,
}

fn local_datetime(ms: i64, tz_offset_secs: i64) -> LocalDateTime {
    let local_secs = ms.div_euclid(1000) + tz_offset_secs;
    let days = local_secs.div_euclid(86_400);
    let day_secs = local_secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    // 1970-01-01 was a Thursday (index 4).
    let weekday = (days + 4).rem_euclid(7) as usize;
    LocalDateTime {
        days,
        year,
        month,
        day,
        weekday,
        hour: (day_secs / 3600) as u32,
        minute: ((day_secs % 3600) / 60) as u32,
    }
}

/// Howard Hinnant's civil-from-days algorithm (days since 1970-01-01).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m as u32, d as u32)
}

fn fmt_12h(hour: u32, minute: u32) -> String {
    let suffix = if hour < 12 { "AM" } else { "PM" };
    let h12 = match hour % 12 {
        0 => 12,
        h => h,
    };
    format!("{h12}:{minute:02} {suffix}")
}

/// Compact local clock time (e.g. `3:13 PM`).
pub fn format_clock_time(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let dt = local_datetime(ms, local_tz_offset_secs());
    fmt_12h(dt.hour, dt.minute)
}

/// Relative sidebar timestamp matching Google Messages (`now`, `37 min`, `2:12 PM`, `Thu`, `Dec 18`).
pub fn format_sidebar_time(ms: i64) -> String {
    format_sidebar_time_at(ms, now_ms(), local_tz_offset_secs())
}

fn format_sidebar_time_at(ms: i64, now: i64, tz_offset_secs: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let age_secs = (now - ms) / 1000;
    if (0..60).contains(&age_secs) {
        return "now".to_owned();
    }
    if (60..3600).contains(&age_secs) {
        return format!("{} min", age_secs / 60);
    }
    let dt = local_datetime(ms, tz_offset_secs);
    let cur = local_datetime(now, tz_offset_secs);
    let day_diff = cur.days - dt.days;
    if day_diff == 0 {
        fmt_12h(dt.hour, dt.minute)
    } else if (1..7).contains(&day_diff) {
        SHORT_DAYS[dt.weekday].to_owned()
    } else if dt.year == cur.year {
        format!("{} {}", SHORT_MONTHS[(dt.month - 1) as usize], dt.day)
    } else {
        format!("{}/{}/{:02}", dt.month, dt.day, dt.year.rem_euclid(100))
    }
}

/// Centered thread divider timestamp (`3:12 PM`, `Saturday · 1:13 PM`, `Dec 18 · 4:05 PM`).
pub fn format_thread_divider(ms: i64) -> String {
    format_thread_divider_at(ms, now_ms(), local_tz_offset_secs())
}

fn format_thread_divider_at(ms: i64, now: i64, tz_offset_secs: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let dt = local_datetime(ms, tz_offset_secs);
    let cur = local_datetime(now, tz_offset_secs);
    let clock = fmt_12h(dt.hour, dt.minute);
    let day_diff = cur.days - dt.days;
    if day_diff == 0 {
        clock
    } else if (1..7).contains(&day_diff) {
        format!("{} · {clock}", LONG_DAYS[dt.weekday])
    } else if dt.year == cur.year {
        format!(
            "{} {} · {clock}",
            SHORT_MONTHS[(dt.month - 1) as usize],
            dt.day
        )
    } else {
        format!(
            "{}/{}/{:02} · {clock}",
            dt.month,
            dt.day,
            dt.year.rem_euclid(100)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PST: i64 = -8 * 3600;
    // 2026-12-27 15:50:00 PST (Sunday) = 2026-12-27 23:50:00 UTC
    const NOW_MS: i64 = 1_798_415_400_000;

    #[test]
    fn extracts_initials_skipping_nicknames() {
        assert_eq!(initials("Sam (Samuel) Gordon"), "SG");
        assert_eq!(initials("Brandon Sneed"), "BS");
        assert_eq!(initials("Irene"), "I");
        assert_eq!(initials("   "), "?");
    }

    #[test]
    fn parses_valid_and_invalid_hex() {
        let fb = hsla(0.5, 0.5, 0.5, 1.0);
        assert_eq!(parse_hex_color("nope", fb), fb);
        assert_ne!(parse_hex_color("#4ECDE6", fb), fb);
    }

    #[test]
    fn formats_sidebar_relative_times() {
        assert_eq!(format_sidebar_time_at(NOW_MS - 20_000, NOW_MS, PST), "now");
        assert_eq!(
            format_sidebar_time_at(NOW_MS - 37 * 60_000, NOW_MS, PST),
            "37 min"
        );
        // Same day 2:12 PM PST (1h38m earlier)
        assert_eq!(
            format_sidebar_time_at(NOW_MS - 98 * 60_000, NOW_MS, PST),
            "2:12 PM"
        );
        // Thursday (3 days earlier)
        assert_eq!(
            format_sidebar_time_at(NOW_MS - 3 * 86_400_000, NOW_MS, PST),
            "Thu"
        );
    }

    #[test]
    fn formats_thread_dividers() {
        assert_eq!(
            format_thread_divider_at(NOW_MS - 98 * 60_000, NOW_MS, PST),
            "2:12 PM"
        );
        assert_eq!(
            format_thread_divider_at(NOW_MS - 86_400_000, NOW_MS, PST),
            "Saturday · 3:50 PM"
        );
        assert_eq!(
            format_thread_divider_at(NOW_MS - 9 * 86_400_000, NOW_MS, PST),
            "Dec 18 · 3:50 PM"
        );
    }

    #[test]
    fn parses_tz_offsets() {
        assert_eq!(parse_tz_offset("-0800"), Some(-28_800));
        assert_eq!(parse_tz_offset("+0530"), Some(19_800));
        assert_eq!(parse_tz_offset("bad"), None);
    }
}
