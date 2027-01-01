use gpui::{
    Context, Hsla, InteractiveElement, IntoElement, Modifiers, ParentElement, Render, Styled,
    SvgRenderer, TestAppContext, VisualTestContext, Window, blue, div, point, px, red,
};
use std::sync::Arc;

use super::{BUTTON, Icon};

const ALL: [Icon; 9] = [
    Icon::Add,
    Icon::Attach,
    Icon::Close,
    Icon::Compose,
    Icon::Emoji,
    Icon::Gif,
    Icon::Search,
    Icon::Send,
    Icon::Sticker,
];

struct Button;

impl Render for Button {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            div()
                .group(BUTTON)
                .size(px(32.0))
                .child(Icon::Send.draw_hoverable(20.0, red(), blue())),
        )
    }
}

fn icon_colors(cx: &mut VisualTestContext) -> Vec<Hsla> {
    cx.run_until_parked();
    cx.update(|window, _| {
        let scene = window.rendered_scene();
        scene.monochrome_sprites.iter().map(|s| s.color).collect()
    })
}

#[test]
fn every_icon_draws_something_and_is_not_cut_off() {
    let renderer = SvgRenderer::new(Arc::new(()));
    for icon in ALL {
        let frame = renderer
            .render_single_frame(icon.art(), 4.0)
            .unwrap_or_else(|err| panic!("{icon:?}: {err}"));
        let size = frame.size(0);
        let (width, height) = (size.width.0 as usize, size.height.0 as usize);
        assert_eq!(width, height, "{icon:?} is not square");
        let pixels = frame.as_bytes(0).expect("one frame");
        let inked = |x: usize, y: usize| pixels[(y * width + x) * 4 + 3] > 0;
        assert!(
            (0..height).any(|y| (0..width).any(|x| inked(x, y))),
            "{icon:?} is blank"
        );
        let last = width - 1;
        assert!(
            !(0..width).any(|i| inked(i, 0) || inked(i, last) || inked(0, i) || inked(last, i)),
            "{icon:?} touches the edge"
        );
    }
}

#[gpui::test]
fn hovering_the_button_recolors_its_icon(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| Button);
    cx.simulate_mouse_move(point(px(200.0), px(200.0)), None, Modifiers::default());
    assert_eq!(icon_colors(cx), [red()]);
    // Inside the button, outside the icon.
    cx.simulate_mouse_move(point(px(30.0), px(30.0)), None, Modifiers::default());
    assert_eq!(icon_colors(cx), [blue()]);
}
