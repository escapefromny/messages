//! Maps our GNOME libadwaita [`Palette`] into `gpui_component::Theme` so every
//! kit control renders with authentic light/dark + system accent colors.

use gpui::App;
use gpui_component::{Theme, ThemeMode};

use crate::adwaita::Palette;

pub fn apply(p: &Palette, cx: &mut App) {
    let mode = if p.is_dark() {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);

    let theme = Theme::global_mut(cx);
    let c = &mut theme.colors;
    c.background = p.view_bg;
    c.foreground = p.view_fg;
    c.popover = p.card_bg;
    c.popover_foreground = p.window_fg;
    c.border = p.card_border;
    c.input = p.input_border;

    c.primary = p.accent_bg;
    c.primary_foreground = p.accent_fg;
    let mut primary_hover = p.accent_bg;
    primary_hover.l = (primary_hover.l + 0.04).min(1.0);
    c.primary_hover = primary_hover;
    let mut primary_active = p.accent_bg;
    primary_active.l = (primary_active.l - 0.06).max(0.0);
    c.primary_active = primary_active;

    c.secondary = p.card_bg;
    c.secondary_foreground = p.view_fg;
    c.secondary_hover = p.card_hover;
    c.secondary_active = p.card_hover;

    c.muted = p.card_hover;
    c.muted_foreground = p.muted_fg;
    c.accent = p.card_hover;
    c.accent_foreground = p.window_fg;

    c.danger = p.destructive_bg;
    c.danger_foreground = p.destructive_fg;
    c.danger_hover = p.destructive_bg;
    c.danger_active = p.destructive_bg;

    c.sidebar = p.sidebar_bg;
    c.sidebar_foreground = p.sidebar_fg;
    c.sidebar_border = p.sidebar_border;
    c.sidebar_accent = p.sidebar_selected;
    c.sidebar_accent_foreground = p.sidebar_fg;
    c.sidebar_primary = p.accent_bg;
    c.sidebar_primary_foreground = p.accent_fg;

    c.list_active = p.sidebar_selected;
    c.list_active_border = p.card_border;
}
