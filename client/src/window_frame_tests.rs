use super::*;

fn tiled(top: bool, right: bool, bottom: bool, left: bool) -> WindowFrame {
    WindowFrame {
        tiling: Some(Tiling {
            top,
            left,
            right,
            bottom,
        }),
        margin: MARGIN,
    }
}

const SURFACE: Size<Pixels> = Size {
    width: px(1000.0),
    height: px(700.0),
};

#[test]
fn free_window_has_all_margins_corners_and_grips() {
    let frame = tiled(false, false, false, false);
    assert_eq!(frame.margins(), Edges::all(MARGIN));
    assert_eq!(frame.corners(), Corners::all(RADIUS));
    assert_eq!(frame.inner_corners(), Corners::all(RADIUS - px(1.0)));
    assert_eq!(frame.inner_size(SURFACE), size(px(920.0), px(620.0)));
    if !cfg!(target_os = "macos") {
        let win = size(px(860.0), px(640.0));
        assert_eq!(frame.inner_size(WindowFrame::surface_for(win)), win);
    }
    assert!(EDGES.into_iter().all(|edge| frame.can_resize(edge)));
    let region = frame.input_region(SURFACE);
    assert_eq!(region.origin, point(px(30.0), px(30.0)));
    assert_eq!(region.size, size(px(940.0), px(640.0)));
}

#[test]
fn maximized_window_drops_frame() {
    let frame = tiled(true, true, true, true);
    assert_eq!(frame.margins(), Edges::default());
    assert_eq!(frame.corners(), Corners::default());
    assert_eq!(frame.inner_corners(), Corners::default());
    assert_eq!(frame.inner_size(SURFACE), SURFACE);
    assert!(!EDGES.into_iter().any(|edge| frame.can_resize(edge)));
}

#[test]
fn server_frame_is_left_alone() {
    let frame = WindowFrame::default();
    assert_eq!(frame.inner_size(SURFACE), SURFACE);
    assert_eq!(frame.corners(), Corners::default());
    assert_eq!(frame.inner_corners(), Corners::default());
    assert!(!frame.can_resize(ResizeEdge::Top));
}

#[test]
fn shadow_fits_within_margin() {
    for layer in shadow(true) {
        let reach = layer.offset.y + layer.spread_radius + layer.blur_radius * 3.0;
        assert!(reach <= MARGIN, "{reach:?}");
    }
}
