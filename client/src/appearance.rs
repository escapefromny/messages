//! How the app looks: the desktop's own colours, from [`efnyui::theme`], by
//! what they are used for here, and its interface font.

use std::process::Command;

use efnyui::theme::Theme;
use efnyui::theme::color::{faded, mix, text_on};
use gpui::{Hsla, Rgba};
use zbus::MatchRule;
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::OwnedValue;

const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_SETTINGS: &str = "org.freedesktop.portal.Settings";
const INTERFACE_NS: &str = "org.gnome.desktop.interface";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    dark: bool,
    pub window_bg: Hsla,
    pub window_fg: Hsla,
    pub muted_fg: Hsla,
    /// In the title bar. This and the sidebar's background are others while
    /// another window is in use ([`Palette::in_use`]).
    pub title_fg: Hsla,
    pub sidebar_bg: Hsla,
    sidebar_used: Hsla,
    sidebar_away: Hsla,
    pub sidebar_fg: Hsla,
    pub sidebar_border: Hsla,
    pub sidebar_selected: Hsla,
    pub sidebar_hover: Hsla,
    /// What someone else wrote, and the like. Not see-through, as some of it
    /// is drawn over something.
    pub card_bg: Hsla,
    pub card_border: Hsla,
    pub card_hover: Hsla,
    /// What opens over the rest.
    pub popover_bg: Hsla,
    pub popover_fg: Hsla,
    pub popover_border: Hsla,
    pub row_separator: Hsla,
    /// The accent to write on, and the one to write with.
    pub accent_bg: Hsla,
    pub accent_fg: Hsla,
    pub accent_text: Hsla,
    pub destructive_bg: Hsla,
    pub destructive_fg: Hsla,
    pub input_bg: Hsla,
    pub input_border: Hsla,
    pub warning_fg: Hsla,
}

impl From<Theme> for Palette {
    fn from(theme: Theme) -> Self {
        let app = theme.app;
        let of = |color: Rgba, part: f32| Hsla::from(faded(color, part));
        let text = Rgba { a: 1.0, ..app.text };
        let window_fg = Hsla::from(app.text);
        Self {
            dark: window_fg.l > Hsla::from(app.window).l,
            window_bg: app.window.into(),
            window_fg,
            muted_fg: app.faint.into(),
            title_fg: window_fg,
            sidebar_bg: app.sidebar.into(),
            sidebar_used: app.sidebar.into(),
            sidebar_away: app.sidebar_away.into(),
            sidebar_fg: app.sidebar_text.into(),
            sidebar_border: app.sidebar_edge.into(),
            // As much of the text's colour as libadwaita's stylesheet has.
            sidebar_selected: of(app.sidebar_text, 0.1),
            sidebar_hover: of(app.sidebar_text, 0.07),
            card_bg: mix(app.window, text, 0.1 * app.text.a).into(),
            card_border: app.edge.into(),
            card_hover: of(app.text, 0.1),
            popover_bg: theme.fill.into(),
            popover_fg: theme.text.into(),
            popover_border: theme.edge.into(),
            row_separator: app.edge.into(),
            accent_bg: theme.hot.into(),
            accent_fg: theme.on_hot.into(),
            accent_text: theme.link.into(),
            destructive_bg: app.danger.into(),
            destructive_fg: text_on(app.danger).into(),
            input_bg: of(app.text, 0.1),
            input_border: app.edge.into(),
            warning_fg: app.warn.into(),
        }
    }
}

impl Palette {
    /// Returns `true` when what is written is lighter than its background.
    pub fn is_dark(&self) -> bool {
        self.dark
    }

    /// For a window that is the one in use, or not.
    pub fn in_use(&mut self, used: bool) {
        self.sidebar_bg = if used { self.sidebar_used } else { self.sidebar_away };
        self.title_fg = self.window_fg.opacity(if used { 1.0 } else { 0.5 });
    }
}

/// The colours plus the interface font family.
#[derive(Clone, Debug, PartialEq)]
pub struct Appearance {
    pub palette: Palette,
    pub font_family: String,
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

/// Watches the desktop portal's `SettingChanged` signal on a background
/// thread and sends the font family whenever it is another.
///
/// The thread ends with the first change after the receiver is dropped.
pub fn watch_font_family() -> async_channel::Receiver<String> {
    let (tx, rx) = async_channel::unbounded();
    std::thread::spawn(move || {
        let Ok(heard) = changes() else {
            return;
        };
        let mut last = read_font_family();
        for message in heard {
            let Ok(message) = message else {
                return;
            };
            let body = message.body();
            let Ok((ns, key, _)) = body.deserialize::<(String, String, OwnedValue)>() else {
                continue;
            };
            if ns != INTERFACE_NS || key != "font-name" {
                continue;
            }
            let next = read_font_family();
            if next != last {
                last.clone_from(&next);
                if tx.send_blocking(next).is_err() {
                    return;
                }
            }
        }
    });
    rx
}

fn changes() -> zbus::Result<MessageIterator> {
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(PORTAL_SETTINGS)?
        .member("SettingChanged")?
        .path(PORTAL_PATH)?
        .build();
    MessageIterator::for_match_rule(rule, &Connection::session()?, None)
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
    use efnyui::theme::{Scheme, System};
    use gpui::rgb;

    use super::*;

    fn palette(scheme: Scheme) -> (Theme, Palette) {
        // Not one of GNOME's nine, which it used to be made into.
        let accent = Some(rgb(0x7F_FF3A));
        let theme = Theme::of(&System { scheme, accent, ..System::default() });
        (theme, theme.into())
    }

    #[test]
    fn it_is_the_desktops_in_light_and_dark_and_with_any_accent() {
        for scheme in [Scheme::Light, Scheme::Dark] {
            let (theme, p) = palette(scheme);
            assert_eq!(p.is_dark(), scheme == Scheme::Dark);
            assert_eq!(p.accent_bg, rgb(0x7F_FF3A).into());
            assert_eq!(p.window_bg, theme.app.window.into());
            assert_eq!(p.popover_bg, theme.fill.into());
        }
    }

    #[test]
    fn nothing_shows_through_what_is_drawn_over_something() {
        for scheme in [Scheme::Light, Scheme::Dark] {
            let (_, p) = palette(scheme);
            assert_eq!((p.card_bg.a, p.popover_bg.a), (1.0, 1.0));
            assert_ne!(p.card_bg, p.window_bg, "a bubble shows on the window");
        }
    }

    #[test]
    fn the_sidebar_and_the_title_are_others_while_another_window_is_in_use() {
        let (theme, mut p) = palette(Scheme::Dark);
        let used = p;
        p.in_use(false);
        assert_eq!(p.sidebar_bg, theme.app.sidebar_away.into());
        assert_ne!(p.title_fg, used.title_fg);
        p.in_use(true);
        assert_eq!(p, used);
    }

    #[test]
    fn parses_the_font_family_out_of_the_setting() {
        assert_eq!(parse_font_family("'Adwaita Sans 11'"), "Adwaita Sans");
        assert_eq!(parse_font_family("'Ubuntu Sans 10.5'"), "Ubuntu Sans");
        assert_eq!(parse_font_family(""), "");
    }
}
