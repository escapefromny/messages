//! A column of rows inside a scroll container that keeps what is being read in place.
//!
//! When rows are inserted or change height above the viewport, the scroll offset moves with them
//! in the same frame, so nothing visible jumps.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Refineable, ScrollHandle, Style, StyleRefinement, Styled, Window, point, px,
};

/// Where each row was in the last frame, from the top of the column.
#[derive(Clone, Default)]
pub(crate) struct ScrollAnchor {
    tops: Rc<RefCell<Vec<(String, Pixels)>>>,
    skip: Rc<Cell<bool>>,
}

impl ScrollAnchor {
    /// Leaves the next frame alone, because the container is about to be scrolled elsewhere.
    pub(crate) fn skip_next_frame(&self) {
        self.skip.set(true);
    }

    /// Returns how far to move `offset` so that the first row starting in view stays where it was,
    /// or else the row that fills the view.
    fn shift(&self, tops: Vec<(String, Pixels)>, offset: Pixels, max_offset: Pixels) -> Pixels {
        let previous = self.tops.replace(tops);
        if self.skip.take() {
            return px(0.0);
        }
        let tops = self.tops.borrow();
        let in_view = previous.partition_point(|(_, top)| *top < -offset);
        let (above, starting) = previous.split_at(in_view);
        let moved = starting
            .iter()
            .chain(above.iter().rev())
            .find_map(|(id, before)| {
                let (_, after) = tops.iter().find(|(other, _)| other == id)?;
                Some(*after - *before)
            })
            .unwrap_or_default();
        (offset - moved).clamp(-max_offset, px(0.0)) - offset
    }
}

/// The only child of the container that `scroll` tracks.
pub(crate) struct AnchoredRows {
    anchor: ScrollAnchor,
    scroll: ScrollHandle,
    style: StyleRefinement,
    rows: Vec<(Option<String>, AnyElement)>,
}

impl AnchoredRows {
    pub(crate) fn new(anchor: &ScrollAnchor, scroll: &ScrollHandle) -> Self {
        Self {
            anchor: anchor.clone(),
            scroll: scroll.clone(),
            style: StyleRefinement::default(),
            rows: Vec::new(),
        }
    }

    /// Adds a row that is recognized by `id` in later frames.
    pub(crate) fn push(&mut self, id: &str, row: impl IntoElement) {
        self.rows
            .push((Some(id.to_owned()), row.into_any_element()));
    }

    /// Adds a row that nothing is anchored to, such as a divider.
    pub(crate) fn push_unanchored(&mut self, row: impl IntoElement) {
        self.rows.push((None, row.into_any_element()));
    }
}

impl Styled for AnchoredRows {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Element for AnchoredRows {
    type RequestLayoutState = Vec<LayoutId>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Vec<LayoutId>) {
        let mut style = Style::default();
        style.refine(&self.style);
        let rows: Vec<LayoutId> = self
            .rows
            .iter_mut()
            .map(|(_, row)| row.request_layout(window, cx))
            .collect();
        (window.request_layout(style, rows.iter().copied(), cx), rows)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layouts: &mut Vec<LayoutId>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut tops = Vec::with_capacity(self.rows.len());
        for ((id, _), layout) in self.rows.iter().zip(layouts) {
            if let Some(id) = id {
                let top = window.layout_bounds(*layout).origin.y - bounds.origin.y;
                tops.push((id.clone(), top));
            }
        }
        let offset = self.scroll.offset();
        let shift = self
            .anchor
            .shift(tops, offset.y, self.scroll.max_offset().y);
        if shift != px(0.0) {
            self.scroll.set_offset(point(offset.x, offset.y + shift));
        }
        // The container already applied its old offset to this frame, so add the rest here.
        window.with_element_offset(point(px(0.0), shift), |window| {
            for (_, row) in &mut self.rows {
                row.prepaint(window, cx);
            }
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Vec<LayoutId>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        for (_, row) in &mut self.rows {
            row.paint(window, cx);
        }
    }
}

#[cfg(test)]
#[path = "anchored_rows_tests.rs"]
mod tests;
