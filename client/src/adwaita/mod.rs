//! Authentic libadwaita light and dark palettes and live GNOME appearance watching.

mod portal;

use gpui::{Hsla, rgba};

pub use portal::{read_appearance, watch_appearance};

/// System light/dark color scheme preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorScheme {
    #[default]
    Light,
    Dark,
}

/// Official GNOME / libadwaita accent colors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccentColor {
    #[default]
    Blue,
    Teal,
    Green,
    Yellow,
    Orange,
    Red,
    Pink,
    Purple,
    Slate,
}

impl AccentColor {
    /// All nine GNOME accent colors and their canonical hex RGB values.
    const ALL: [(Self, u32); 9] = [
        (Self::Blue, 0x3584e4),
        (Self::Teal, 0x2190a4),
        (Self::Green, 0x3a944a),
        (Self::Yellow, 0xc88800),
        (Self::Orange, 0xed5b00),
        (Self::Red, 0xe62d42),
        (Self::Pink, 0xd56199),
        (Self::Purple, 0x9141ac),
        (Self::Slate, 0x6f8396),
    ];

    /// Parses a GNOME `accent-color` gsettings value (e.g. `'teal'` or `teal`).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().trim_matches('\'').to_ascii_lowercase().as_str() {
            "blue" => Some(Self::Blue),
            "teal" => Some(Self::Teal),
            "green" => Some(Self::Green),
            "yellow" => Some(Self::Yellow),
            "orange" => Some(Self::Orange),
            "red" => Some(Self::Red),
            "pink" => Some(Self::Pink),
            "purple" => Some(Self::Purple),
            "slate" => Some(Self::Slate),
            _ => None,
        }
    }

    /// Maps an XDG portal `(r, g, b)` accent color in `0.0..=1.0` to the nearest GNOME accent.
    pub fn from_portal_rgb(r: f64, g: f64, b: f64) -> Option<Self> {
        if !(0.0..=1.0).contains(&r) || !(0.0..=1.0).contains(&g) || !(0.0..=1.0).contains(&b) {
            return None;
        }
        Self::ALL
            .into_iter()
            .min_by(|(_, a), (_, c)| rgb_dist_sq(r, g, b, *a).total_cmp(&rgb_dist_sq(r, g, b, *c)))
            .map(|(accent, _)| accent)
    }

    /// Primary background color for this accent (`--accent-bg-color`).
    pub fn bg(self) -> Hsla {
        let hex = Self::ALL
            .into_iter()
            .find_map(|(accent, hex)| (accent == self).then_some(hex))
            .unwrap_or(0x3584e4);
        rgb_opaque(hex)
    }
}

fn rgb_dist_sq(r: f64, g: f64, b: f64, hex: u32) -> f64 {
    let hr = f64::from((hex >> 16) & 0xff) / 255.0;
    let hg = f64::from((hex >> 8) & 0xff) / 255.0;
    let hb = f64::from(hex & 0xff) / 255.0;
    (r - hr).powi(2) + (g - hg).powi(2) + (b - hb).powi(2)
}

fn rgb_opaque(rgb: u32) -> Hsla {
    rgba((rgb << 8) | 0xff).into()
}

fn rgba_hex(hex: u32) -> Hsla {
    rgba(hex).into()
}

/// Complete libadwaita color token set for Light or Dark mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub scheme: ColorScheme,
    pub accent: AccentColor,
    pub window_bg: Hsla,
    pub window_fg: Hsla,
    pub view_bg: Hsla,
    pub view_fg: Hsla,
    pub headerbar_bg: Hsla,
    pub headerbar_fg: Hsla,
    pub headerbar_border: Hsla,
    pub sidebar_bg: Hsla,
    pub sidebar_fg: Hsla,
    pub sidebar_border: Hsla,
    pub sidebar_selected: Hsla,
    pub card_bg: Hsla,
    pub card_border: Hsla,
    pub card_hover: Hsla,
    pub row_separator: Hsla,
    pub muted_fg: Hsla,
    pub accent_bg: Hsla,
    pub accent_fg: Hsla,
    pub switch_off: Hsla,
    pub slider_track: Hsla,
    pub destructive_bg: Hsla,
    pub destructive_fg: Hsla,
    pub input_bg: Hsla,
    pub input_border: Hsla,
    pub success_fg: Hsla,
    pub warning_fg: Hsla,
}

impl Palette {
    /// Builds the libadwaita palette for the given scheme and GNOME accent color.
    pub fn new(scheme: ColorScheme, accent: AccentColor) -> Self {
        match scheme {
            ColorScheme::Light => Self::light(accent),
            ColorScheme::Dark => Self::dark(accent),
        }
    }

    /// Official libadwaita light palette with the given GNOME accent color.
    pub fn light(accent: AccentColor) -> Self {
        Self {
            scheme: ColorScheme::Light,
            accent,
            window_bg: rgb_opaque(0xfafafb),
            window_fg: rgba_hex(0x0000_06cc),
            view_bg: rgb_opaque(0xffffff),
            view_fg: rgba_hex(0x0000_06cc),
            headerbar_bg: rgb_opaque(0xffffff),
            headerbar_fg: rgba_hex(0x0000_06cc),
            headerbar_border: rgba_hex(0x0000_061f),
            sidebar_bg: rgb_opaque(0xebebed),
            sidebar_fg: rgba_hex(0x0000_06cc),
            sidebar_border: rgba_hex(0x0000_061a),
            sidebar_selected: rgba_hex(0x0000_061a),
            card_bg: rgb_opaque(0xffffff),
            card_border: rgba_hex(0x0000_061a),
            card_hover: rgba_hex(0x0000_060a),
            row_separator: rgba_hex(0x0000_0617),
            muted_fg: rgba_hex(0x0000_068c),
            accent_bg: accent.bg(),
            accent_fg: rgb_opaque(0xffffff),
            switch_off: rgba_hex(0x0000_0629),
            slider_track: rgba_hex(0x0000_0626),
            destructive_bg: rgb_opaque(0xe01b24),
            destructive_fg: rgb_opaque(0xffffff),
            input_bg: rgba_hex(0x0000_060f),
            input_border: rgba_hex(0x0000_062e),
            success_fg: rgb_opaque(0x1b8553),
            warning_fg: rgb_opaque(0x9c6e03),
        }
    }

    /// Official libadwaita dark palette with the given GNOME accent color.
    pub fn dark(accent: AccentColor) -> Self {
        Self {
            scheme: ColorScheme::Dark,
            accent,
            window_bg: rgb_opaque(0x222226),
            window_fg: rgb_opaque(0xffffff),
            view_bg: rgb_opaque(0x1d1d20),
            view_fg: rgb_opaque(0xffffff),
            headerbar_bg: rgb_opaque(0x2e2e32),
            headerbar_fg: rgb_opaque(0xffffff),
            headerbar_border: rgba_hex(0xffff_ff1a),
            sidebar_bg: rgb_opaque(0x2e2e32),
            sidebar_fg: rgb_opaque(0xffffff),
            sidebar_border: rgba_hex(0x0000_005c),
            sidebar_selected: rgba_hex(0xffff_ff1a),
            card_bg: rgba_hex(0xffff_ff14),
            card_border: rgba_hex(0xffff_ff14),
            card_hover: rgba_hex(0xffff_ff1f),
            row_separator: rgba_hex(0xffff_ff14),
            muted_fg: rgba_hex(0xffff_ff8c),
            accent_bg: accent.bg(),
            accent_fg: rgb_opaque(0xffffff),
            switch_off: rgba_hex(0xffff_ff2e),
            slider_track: rgba_hex(0xffff_ff2e),
            destructive_bg: rgb_opaque(0xc01c28),
            destructive_fg: rgb_opaque(0xffffff),
            input_bg: rgba_hex(0xffff_ff1a),
            input_border: rgba_hex(0xffff_ff2e),
            success_fg: rgb_opaque(0x78e9ab),
            warning_fg: rgb_opaque(0xf8e45c),
        }
    }

    /// Returns `true` when using the dark color scheme.
    pub fn is_dark(&self) -> bool {
        self.scheme == ColorScheme::Dark
    }
}

/// Resolved system appearance: libadwaita palette plus interface font family.
#[derive(Clone, Debug, PartialEq)]
pub struct Appearance {
    pub palette: Palette,
    pub font_family: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_match_scheme_and_accent() {
        let light = Palette::new(ColorScheme::Light, AccentColor::Blue);
        let dark = Palette::new(ColorScheme::Dark, AccentColor::Purple);
        assert!(!light.is_dark());
        assert!(dark.is_dark());
        assert_ne!(light.window_bg, dark.window_bg);
        assert_eq!(light.accent_bg, AccentColor::Blue.bg());
        assert_eq!(dark.accent_bg, AccentColor::Purple.bg());
    }

    #[test]
    fn parses_all_gnome_accents() {
        let cases = [
            ("'blue'", AccentColor::Blue),
            ("'teal'", AccentColor::Teal),
            ("'green'", AccentColor::Green),
            ("'yellow'", AccentColor::Yellow),
            ("'orange'", AccentColor::Orange),
            ("'red'", AccentColor::Red),
            ("'pink'", AccentColor::Pink),
            ("'purple'", AccentColor::Purple),
            ("'slate'", AccentColor::Slate),
        ];
        for (raw, expected) in cases {
            assert_eq!(AccentColor::parse(raw), Some(expected));
        }
        assert_eq!(AccentColor::parse("'unknown'"), None);
    }

    #[test]
    fn maps_portal_rgb_to_exact_accent() {
        for (accent, hex) in AccentColor::ALL {
            let r = f64::from((hex >> 16) & 0xff) / 255.0;
            let g = f64::from((hex >> 8) & 0xff) / 255.0;
            let b = f64::from(hex & 0xff) / 255.0;
            assert_eq!(AccentColor::from_portal_rgb(r, g, b), Some(accent));
        }
        assert_eq!(AccentColor::from_portal_rgb(-0.1, 0.5, 0.5), None);
        assert_eq!(AccentColor::from_portal_rgb(1.2, 0.5, 0.5), None);
    }
}
