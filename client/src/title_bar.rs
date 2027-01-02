//! How high the title bar is, and where macOS puts its buttons in it. The
//! buttons of any other desktop are [`efnyui::buttons`].

use efnyui::buttons;
use gpui::{AnyElement, Pixels, Point, Window, WindowButton, point, px};

pub use efnyui::buttons::{INSET as BUTTONS_INSET, double_click};

pub const HEIGHT: Pixels = px(44.0);

/// Where macOS should place system traffic lights if built on macOS.
const SYSTEM_BUTTON_SIZE: Pixels = px(14.0);

pub fn system_button_position() -> Point<Pixels> {
    point(px(14.0), (HEIGHT - SYSTEM_BUTTON_SIZE) / 2.0)
}

/// What is free at the right end of the bar, with buttons there or without.
pub fn right_inset(buttons: bool) -> Pixels {
    if buttons { BUTTONS_INSET } else { px(16.0) }
}

/// Draws the buttons at one end of the bar, if there are any.
pub fn window_buttons(end: &[WindowButton], dark: bool, window: &Window) -> Option<AnyElement> {
    buttons::draw(end, dark, window, |window, _| window.remove_window())
}
