//! XDG desktop portal & gsettings reading and live `SettingChanged` signal watching.

use std::process::Command;

use zbus::MatchRule;
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::OwnedValue;

use super::{AccentColor, Appearance, ColorScheme, Palette};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_SETTINGS: &str = "org.freedesktop.portal.Settings";
const APPEARANCE_NS: &str = "org.freedesktop.appearance";
const INTERFACE_NS: &str = "org.gnome.desktop.interface";

/// Reads the current system appearance (palette + interface font).
pub fn read_appearance() -> Appearance {
    Appearance {
        palette: read_palette(),
        font_family: read_font_family(),
    }
}

/// Reads the current system libadwaita palette via XDG portal with gsettings fallback.
pub fn read_palette() -> Palette {
    let bus = Connection::session().ok();
    let scheme = bus
        .as_ref()
        .and_then(portal_color_scheme)
        .or_else(gsettings_color_scheme)
        .unwrap_or(ColorScheme::Light);
    let accent = bus
        .as_ref()
        .and_then(portal_accent_color)
        .or_else(gsettings_accent_color)
        .unwrap_or(AccentColor::Blue);
    Palette::new(scheme, accent)
}

/// Resolves the system interface font family via `gsettings` + `fc-match`.
pub fn read_font_family() -> String {
    let raw = run_output("gsettings", &["get", INTERFACE_NS, "font-name"]);
    let base = parse_font_family(&raw);
    let resolved = if base.is_empty() {
        String::new()
    } else {
        run_output("fc-match", &["-f", "%{family[0]}", base])
    };
    if resolved.is_empty() {
        "sans-serif".to_owned()
    } else {
        resolved
    }
}

/// Watches the desktop portal `SettingChanged` signal on a background thread and sends
/// updated [`Appearance`] snapshots whenever color-scheme, accent-color, or font changes.
///
/// The background thread exits cleanly when the returned receiver is dropped.
pub fn watch_appearance() -> async_channel::Receiver<Appearance> {
    let (tx, rx) = async_channel::unbounded();
    std::thread::spawn(move || {
        let Ok(bus) = Connection::session() else {
            return;
        };
        let Ok(rule) = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(PORTAL_SETTINGS)
            .and_then(|b| b.member("SettingChanged"))
            .and_then(|b| b.path(PORTAL_PATH))
            .map(zbus::match_rule::Builder::build)
        else {
            return;
        };
        let Ok(heard) = MessageIterator::for_match_rule(rule, &bus, None) else {
            return;
        };
        // Prime the portal so it is active and emits signals.
        let _ = portal_read_one(&bus, APPEARANCE_NS, "color-scheme");
        let mut last = read_appearance();
        for message in heard {
            if tx.is_closed() {
                return;
            }
            let Ok(msg) = message else {
                return;
            };
            let Ok((ns, key, _val)) = msg.body().deserialize::<(String, String, OwnedValue)>()
            else {
                continue;
            };
            let relevant = matches!(
                (ns.as_str(), key.as_str()),
                (APPEARANCE_NS, "color-scheme" | "accent-color")
                    | (INTERFACE_NS, "color-scheme" | "accent-color" | "font-name")
            );
            if !relevant {
                continue;
            }
            let next = read_appearance();
            if next != last {
                last = next.clone();
                if tx.send_blocking(next).is_err() {
                    return;
                }
            }
        }
    });
    rx
}

fn portal_read_one(bus: &Connection, namespace: &str, key: &str) -> Option<OwnedValue> {
    let reply = bus
        .call_method(
            Some(PORTAL),
            PORTAL_PATH,
            Some(PORTAL_SETTINGS),
            "ReadOne",
            &(namespace, key),
        )
        .or_else(|_| {
            bus.call_method(
                Some(PORTAL),
                PORTAL_PATH,
                Some(PORTAL_SETTINGS),
                "Read",
                &(namespace, key),
            )
        })
        .ok()?;
    let value = reply.body().deserialize::<OwnedValue>().ok()?;
    Some(unwrap_nested_variant(value))
}

fn unwrap_nested_variant(value: OwnedValue) -> OwnedValue {
    match value.downcast_ref::<zbus::zvariant::Value<'_>>() {
        Ok(inner) => inner.try_to_owned().unwrap_or(value),
        Err(_) => value,
    }
}

fn portal_color_scheme(bus: &Connection) -> Option<ColorScheme> {
    let value = portal_read_one(bus, APPEARANCE_NS, "color-scheme")?;
    let code = u32::try_from(value).ok()?;
    Some(parse_portal_color_scheme(code))
}

fn portal_accent_color(bus: &Connection) -> Option<AccentColor> {
    let value = portal_read_one(bus, APPEARANCE_NS, "accent-color")?;
    let (r, g, b): (f64, f64, f64) = value.try_into().ok()?;
    AccentColor::from_portal_rgb(r, g, b)
}

fn gsettings_color_scheme() -> Option<ColorScheme> {
    let raw = run_output("gsettings", &["get", INTERFACE_NS, "color-scheme"]);
    parse_gsettings_color_scheme(&raw)
}

fn gsettings_accent_color() -> Option<AccentColor> {
    let raw = run_output("gsettings", &["get", INTERFACE_NS, "accent-color"]);
    AccentColor::parse(&raw)
}

fn parse_portal_color_scheme(code: u32) -> ColorScheme {
    if code == 1 {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    }
}

fn parse_gsettings_color_scheme(raw: &str) -> Option<ColorScheme> {
    match raw.trim().trim_matches('\'') {
        "prefer-dark" => Some(ColorScheme::Dark),
        "default" | "prefer-light" => Some(ColorScheme::Light),
        _ => None,
    }
}

fn parse_font_family(setting: &str) -> &str {
    setting
        .trim()
        .trim_matches('\'')
        .trim_end_matches(|c: char| c.is_ascii_digit() || c == '.')
        .trim_end()
}

fn run_output(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_color_schemes_and_font_family() {
        assert_eq!(parse_portal_color_scheme(1), ColorScheme::Dark);
        assert_eq!(parse_portal_color_scheme(0), ColorScheme::Light);
        assert_eq!(parse_portal_color_scheme(2), ColorScheme::Light);

        assert_eq!(
            parse_gsettings_color_scheme("'prefer-dark'\n"),
            Some(ColorScheme::Dark)
        );
        assert_eq!(
            parse_gsettings_color_scheme("'default'"),
            Some(ColorScheme::Light)
        );
        assert_eq!(parse_gsettings_color_scheme(""), None);

        assert_eq!(parse_font_family("'Adwaita Sans 11'"), "Adwaita Sans");
        assert_eq!(parse_font_family("'Ubuntu Sans 10.5'"), "Ubuntu Sans");
        assert_eq!(parse_font_family(""), "");
    }

    #[test]
    fn unwraps_nested_portal_variant_for_accent_tuple() {
        let inner = zbus::zvariant::Value::from((0.208_f64, 0.518_f64, 0.894_f64));
        let wrapped = OwnedValue::try_from(zbus::zvariant::Value::Value(Box::new(inner))).unwrap();
        let unwrapped = unwrap_nested_variant(wrapped);
        let (r, g, b): (f64, f64, f64) = unwrapped.try_into().unwrap();
        assert_eq!(
            AccentColor::from_portal_rgb(r, g, b),
            Some(AccentColor::Blue)
        );
    }
}
