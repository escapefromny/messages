//! Custom title bar helpers: macOS-style traffic-light window controls,
//! drag region behavior, and hover gating.

use gpui::{
    AnyElement, App, Bounds, Decorations, Hsla, IntoElement, MouseButton, ParentElement,
    PathBuilder, Pixels, Point, Styled, Window, WindowButton, WindowControls, canvas, div, point,
    prelude::*, px, rgb,
};

/// Title bar / header bar height shared by sidebar and content pane.
pub const HEIGHT: Pixels = px(44.0);

/// Where macOS should place system traffic lights if built on macOS.
const SYSTEM_BUTTON_SIZE: Pixels = px(14.0);

pub fn system_button_position() -> Point<Pixels> {
    point(px(14.0), (HEIGHT - SYSTEM_BUTTON_SIZE) / 2.0)
}

/// Returns which traffic-light buttons should be drawn on the left side.
pub fn left_buttons(window: &Window) -> Vec<WindowButton> {
    if cfg!(target_os = "macos") || window.window_decorations() == Decorations::Server {
        return Vec::new();
    }
    supported_buttons(window.window_controls())
}

fn supported_buttons(supported: WindowControls) -> Vec<WindowButton> {
    [
        WindowButton::Close,
        WindowButton::Minimize,
        WindowButton::Maximize,
    ]
    .into_iter()
    .filter(|button| match button {
        WindowButton::Close => true,
        WindowButton::Minimize => supported.minimize,
        WindowButton::Maximize => supported.maximize,
    })
    .collect()
}

/// Double-click title bar action.
pub fn double_click(window: &Window) {
    if cfg!(target_os = "macos") {
        window.titlebar_double_click();
    } else {
        window.zoom_window();
    }
}

/// On Wayland, GPUI can keep hover state at the last pointer position after the
/// pointer leaves the window; gating hover styles on `is_window_hovered` avoids
/// stuck hover highlights.
pub fn mouse_is_inside(window: &Window) -> bool {
    cfg!(target_os = "macos") || window.is_window_hovered()
}

/// Renders macOS-style traffic-light controls (close, minimize, zoom).
pub fn traffic_lights(
    buttons: &[WindowButton],
    active: bool,
    hoverable: bool,
    idle: Hsla,
    close: impl Fn(&mut Window, &mut App) + Clone + 'static,
) -> Option<AnyElement> {
    const GROUP: &str = "window-buttons";
    if buttons.is_empty() {
        return None;
    }
    let circles: Vec<_> = buttons
        .iter()
        .map(|&button| {
            let color = match button {
                WindowButton::Close => rgb(0xff5f57),
                WindowButton::Minimize => rgb(0xfebc2e),
                WindowButton::Maximize => rgb(0x28c840),
            };
            let close = close.clone();
            div()
                .id(button.id())
                .size(px(12.0))
                .rounded_full()
                .bg(if active { color.into() } else { idle })
                .group_hover(GROUP, move |style| style.bg(color))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(move |_, window, cx| match button {
                    WindowButton::Close => close(window, cx),
                    WindowButton::Minimize => window.minimize_window(),
                    WindowButton::Maximize => window.zoom_window(),
                })
                .child(
                    div()
                        .size_full()
                        .invisible()
                        .group_hover(GROUP, |style| style.visible())
                        .child(
                            canvas(
                                |_, _, _| {},
                                move |bounds, _, window, _| paint_symbol(button, bounds, window),
                            )
                            .size_full(),
                        ),
                )
        })
        .collect();
    Some(
        div()
            .when(hoverable, |side| side.group(GROUP))
            .flex()
            .flex_none()
            .h_full()
            .items_center()
            .gap(px(8.0))
            .px(px(14.0))
            .children(circles)
            .into_any_element(),
    )
}

fn paint_symbol(button: WindowButton, bounds: Bounds<Pixels>, window: &mut Window) {
    let at = |x: f32, y: f32| {
        point(
            bounds.left() + bounds.size.width * x,
            bounds.top() + bounds.size.height * y,
        )
    };
    let strokes: &[[Point<Pixels>; 2]] = &match button {
        WindowButton::Close => [[at(0.3, 0.3), at(0.7, 0.7)], [at(0.7, 0.3), at(0.3, 0.7)]],
        WindowButton::Minimize => [[at(0.24, 0.5), at(0.76, 0.5)]; 2],
        WindowButton::Maximize => [
            [at(0.24, 0.5), at(0.76, 0.5)],
            [at(0.5, 0.24), at(0.5, 0.76)],
        ],
    };
    for stroke in strokes {
        let mut path = PathBuilder::stroke(px(1.2));
        path.add_polygon(stroke, false);
        if let Ok(path) = path.build() {
            window.paint_path(path, gpui::black().opacity(0.65));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_all_traffic_lights_when_supported() {
        let buttons = supported_buttons(WindowControls::default());
        assert_eq!(
            buttons,
            vec![
                WindowButton::Close,
                WindowButton::Minimize,
                WindowButton::Maximize,
            ]
        );
    }

    #[test]
    fn omits_unsupported_minimize_and_maximize() {
        let controls = WindowControls {
            minimize: false,
            maximize: false,
            ..WindowControls::default()
        };
        assert_eq!(supported_buttons(controls), vec![WindowButton::Close]);
    }
}
