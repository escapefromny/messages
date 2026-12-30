use std::cell::RefCell;

use gpui::{
    Context, InteractiveElement, ParentElement, Render, StatefulInteractiveElement, Styled,
    TestAppContext, div, size,
};

use super::*;

/// A 100px viewport over 40px rows, bottom-aligned like the message list.
struct Rows {
    count: usize,
    scroll: ScrollHandle,
    anchor: ScrollAnchor,
    /// Where the last row was drawn, frame by frame.
    last_row_tops: Rc<RefCell<Vec<Pixels>>>,
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let last_row_tops = Rc::clone(&self.last_row_tops);
        let content = div()
            .min_h_full()
            .flex()
            .flex_col()
            .justify_end()
            .children((0..self.count).map(|_| div().h(px(40.0)).flex_none()))
            .on_children_prepainted(move |rows, _, _| {
                if let Some(last) = rows.last() {
                    last_row_tops.borrow_mut().push(last.origin.y);
                }
            });
        div()
            .id("rows")
            .h(px(100.0))
            .w(px(100.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(self.anchor.wrap(&self.scroll, content))
    }
}

struct Grown {
    offset: Pixels,
    max_offset: Pixels,
    /// How far the last row moved, in the first frame with the new rows and in the last frame.
    moved: (Pixels, Pixels),
}

/// Scrolls a list of `before` rows to `offset`, then grows it to `after` rows.
fn grow(
    cx: &mut TestAppContext,
    (before, after): (usize, usize),
    offset: f32,
    hold: bool,
) -> Grown {
    let window = cx.open_window(size(px(100.0), px(100.0)), |_, _| Rows {
        count: before,
        scroll: ScrollHandle::new(),
        anchor: ScrollAnchor::default(),
        last_row_tops: Rc::default(),
    });
    cx.run_until_parked();
    let (scroll, tops) = window
        .update(cx, |rows, _, cx| {
            rows.scroll.set_offset(point(px(0.0), px(offset)));
            cx.notify();
            (rows.scroll.clone(), Rc::clone(&rows.last_row_tops))
        })
        .expect("window is open");
    cx.run_until_parked();
    let top = tops.take().pop().expect("a frame was drawn");
    window
        .update(cx, |rows, _, cx| {
            rows.count = after;
            if hold {
                rows.anchor.hold();
            }
            cx.notify();
        })
        .expect("window is open");
    cx.run_until_parked();
    let tops = tops.take();
    Grown {
        offset: scroll.offset().y,
        max_offset: scroll.max_offset().y,
        moved: (tops[0] - top, tops[tops.len() - 1] - top),
    }
}

#[gpui::test]
fn held_growth_keeps_rows_in_place_from_the_first_frame(cx: &mut TestAppContext) {
    let grown = grow(cx, (10, 20), -30.0, true);
    assert_eq!((grown.offset, grown.max_offset), (px(-430.0), px(700.0)));
    assert_eq!(grown.moved, (px(0.0), px(0.0)));
}

#[gpui::test]
fn growth_without_a_hold_pushes_rows_down(cx: &mut TestAppContext) {
    let grown = grow(cx, (10, 20), -30.0, false);
    assert_eq!(grown.offset, px(-30.0));
    assert_eq!(grown.moved, (px(400.0), px(400.0)));
}

#[gpui::test]
fn content_that_did_not_fill_the_viewport_stays_at_the_bottom(cx: &mut TestAppContext) {
    let grown = grow(cx, (1, 10), 0.0, true);
    assert_eq!((grown.offset, grown.max_offset), (px(-300.0), px(300.0)));
    assert_eq!(grown.moved, (px(0.0), px(0.0)));
}

#[test]
fn a_hold_covers_one_frame_and_ignores_shrinking() {
    let anchor = ScrollAnchor::default();
    assert_eq!(anchor.growth_above(px(100.0)), px(0.0));
    anchor.hold();
    assert_eq!(anchor.growth_above(px(150.0)), px(50.0));
    assert_eq!(anchor.growth_above(px(200.0)), px(0.0));
    anchor.hold();
    assert_eq!(anchor.growth_above(px(120.0)), px(0.0));
    anchor.hold();
    anchor.release();
    assert_eq!(anchor.growth_above(px(300.0)), px(0.0));
}
