use gpui::{
    Context, InteractiveElement, ParentElement, Render, StatefulInteractiveElement, TestAppContext,
    WindowHandle, canvas, div, size,
};

use super::*;

/// Where each row was drawn, frame by frame.
type Frames = Rc<RefCell<Vec<Vec<(i64, Pixels)>>>>;

/// A 100px viewport over rows of `(id, height)`, bottom-aligned like the message list.
struct List {
    rows: Vec<(i64, f32)>,
    scroll: ScrollHandle,
    anchor: ScrollAnchor,
    frames: Frames,
}

impl Render for List {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.frames.borrow_mut().push(Vec::new());
        let mut rows = AnchoredRows::new(&self.anchor, &self.scroll)
            .min_h_full()
            .flex()
            .flex_col()
            .justify_end();
        for &(id, height) in &self.rows {
            let frames = Rc::clone(&self.frames);
            let probe = canvas(
                move |bounds, _, _| {
                    if let Some(frame) = frames.borrow_mut().last_mut() {
                        frame.push((id, bounds.origin.y));
                    }
                },
                |_, (), _, _| {},
            );
            let row = div().h(px(height)).flex_none().child(probe.size_full());
            rows.push(&id.to_string(), row);
        }
        div()
            .id("list")
            .h(px(100.0))
            .w(px(100.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(rows)
    }
}

fn rows(ids: impl IntoIterator<Item = i64>) -> Vec<(i64, f32)> {
    ids.into_iter().map(|id| (id, 40.0)).collect()
}

struct Fixture {
    window: WindowHandle<List>,
    scroll: ScrollHandle,
    frames: Frames,
}

impl Fixture {
    fn open(cx: &mut TestAppContext, initial: Vec<(i64, f32)>, offset: f32) -> Self {
        let (scroll, frames) = (ScrollHandle::new(), Frames::default());
        let list = List {
            rows: initial,
            scroll: scroll.clone(),
            anchor: ScrollAnchor::default(),
            frames: Rc::clone(&frames),
        };
        let window = cx.open_window(size(px(100.0), px(100.0)), |_, _| list);
        cx.run_until_parked();
        let fixture = Self {
            window,
            scroll,
            frames,
        };
        fixture.update(cx, |list| list.scroll.set_offset(point(px(0.0), px(offset))));
        fixture
    }

    /// Applies `change` and draws it, returning only the frames it caused.
    fn update(
        &self,
        cx: &mut TestAppContext,
        change: impl FnOnce(&mut List),
    ) -> Vec<Vec<(i64, Pixels)>> {
        self.frames.borrow_mut().clear();
        self.window
            .update(cx, |list, _, cx| {
                change(list);
                cx.notify();
            })
            .expect("window is open");
        cx.run_until_parked();
        self.frames.borrow().clone()
    }
}

fn top_of(frame: &[(i64, Pixels)], id: i64) -> f32 {
    let (_, top) = frame.iter().find(|(row, _)| *row == id).expect("row is drawn");
    f32::from(*top)
}

/// Draws `after` over a list scrolled to `offset`, and checks that row `id` never moves.
fn assert_holds(
    cx: &mut TestAppContext,
    before: Vec<(i64, f32)>,
    offset: f32,
    after: Vec<(i64, f32)>,
    id: i64,
) {
    let fixture = Fixture::open(cx, before, offset);
    let still = fixture.update(cx, |_| {});
    let frames = fixture.update(cx, |list| list.rows = after);
    assert!(!frames.is_empty());
    for frame in &frames {
        assert_eq!(top_of(frame, id), top_of(&still[0], id));
    }
    let settled = fixture.update(cx, |_| {});
    assert_eq!(top_of(&settled[0], id), top_of(&still[0], id));
}

#[gpui::test]
fn rows_inserted_above_do_not_move_the_view(cx: &mut TestAppContext) {
    assert_holds(cx, rows(10..20), -30.0, rows(0..20), 11);
}

#[gpui::test]
fn rows_added_at_both_ends_do_not_move_the_view(cx: &mut TestAppContext) {
    assert_holds(cx, rows(10..20), -90.0, rows(0..25), 13);
}

#[gpui::test]
fn rows_filled_in_between_do_not_move_the_view(cx: &mut TestAppContext) {
    let with_gap = rows((0..5).chain(10..20));
    assert_holds(cx, with_gap, -300.0, rows(0..20), 13);
}

#[gpui::test]
fn a_row_growing_above_does_not_move_the_view(cx: &mut TestAppContext) {
    let mut after = rows(0..10);
    after[1].1 = 200.0;
    assert_holds(cx, rows(0..10), -200.0, after, 5);
}

#[gpui::test]
fn removing_the_first_visible_row_anchors_to_the_next(cx: &mut TestAppContext) {
    // Scrolled to -200: row 5 is first, and 6 takes its place.
    let fixture = Fixture::open(cx, rows(0..20), -200.0);
    let still = fixture.update(cx, |_| {});
    let frames = fixture.update(cx, |list| list.rows.retain(|(id, _)| *id != 5));
    assert_eq!(top_of(&frames[0], 6), top_of(&still[0], 6));
}

#[gpui::test]
fn a_list_that_did_not_fill_the_viewport_stays_at_the_bottom(cx: &mut TestAppContext) {
    assert_holds(cx, rows(9..10), 0.0, rows(0..10), 9);
}

#[gpui::test]
fn the_offset_never_leaves_the_content(cx: &mut TestAppContext) {
    let fixture = Fixture::open(cx, rows(0..20), -400.0);
    fixture.update(cx, |list| list.rows = rows(8..12));
    let (offset, max) = (fixture.scroll.offset().y, fixture.scroll.max_offset().y);
    assert!(offset <= px(0.0) && offset >= -max, "{offset:?} of {max:?}");
}

#[gpui::test]
fn scrolling_to_the_bottom_wins_over_the_anchor(cx: &mut TestAppContext) {
    let fixture = Fixture::open(cx, rows(10..20), -30.0);
    fixture.update(cx, |list| {
        list.rows = rows(0..21);
        list.scroll.scroll_to_bottom();
        list.anchor.skip_next_frame();
    });
    assert_eq!(fixture.scroll.offset().y, -fixture.scroll.max_offset().y);
}

#[gpui::test]
fn another_list_starts_without_an_anchor(cx: &mut TestAppContext) {
    let fixture = Fixture::open(cx, rows(0..20), -200.0);
    fixture.update(cx, |list| list.rows = rows(100..130));
    assert_eq!(fixture.scroll.offset().y, px(-200.0));
}

#[gpui::test]
fn a_last_row_taller_than_the_viewport_does_not_move(cx: &mut TestAppContext) {
    let tall = |first: i64| {
        let mut list = rows(first..13);
        list[12 - first as usize].1 = 600.0;
        list
    };
    // 300px into row 12, which starts at 80px.
    assert_holds(cx, tall(10), -380.0, tall(0), 12);
}
