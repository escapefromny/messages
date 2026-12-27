//! Small pure formatting helpers for avatars and timestamps.

use gpui::{Hsla, hsla, rgb};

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

/// Short readable label from epoch milliseconds (UTC HH:MM or date fallback).
pub fn format_time_ms(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let secs = ms / 1000;
    let day_secs = secs.rem_euclid(86_400);
    let hour = day_secs / 3600;
    let min = (day_secs % 3600) / 60;
    format!("{hour:02}:{min:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
