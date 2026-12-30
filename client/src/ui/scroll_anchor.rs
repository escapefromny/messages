//! Keeps the visible messages in place when older ones are inserted above them.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, ScrollHandle, Window, point, px,
};

/// Remembers the content height between frames, so growth above the viewport can be measured.
#[derive(Clone, Default)]
pub(crate) struct ScrollAnchor {
    height: Rc<Cell<Pixels>>,
    hold: Rc<Cell<bool>>,
}

impl ScrollAnchor {
    /// Treats the next frame's growth as content inserted above the viewport.
    pub(crate) fn hold(&self) {
        self.hold.set(true);
    }

    pub(crate) fn release(&self) {
        self.hold.set(false);
    }

    /// Wraps the only child of the container that `scroll` tracks.
    pub(crate) fn wrap(&self, scroll: &ScrollHandle, child: impl IntoElement) -> AnchoredContent {
        AnchoredContent {
            anchor: self.clone(),
            scroll: scroll.clone(),
            child: child.into_any_element(),
        }
    }

    fn growth_above(&self, height: Pixels) -> Pixels {
        let previous = self.height.replace(height);
        if self.hold.take() {
            (height - previous).max(px(0.0))
        } else {
            px(0.0)
        }
    }
}

pub(crate) struct AnchoredContent {
    anchor: ScrollAnchor,
    scroll: ScrollHandle,
    child: AnyElement,
}

impl Element for AnchoredContent {
    type RequestLayoutState = ();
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
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let growth = self.anchor.growth_above(bounds.size.height);
        if growth > px(0.0) {
            let offset = self.scroll.offset();
            self.scroll.set_offset(point(offset.x, offset.y - growth));
        }
        // The container already applied its old offset to this frame, so shift the rest here.
        window.with_element_offset(point(px(0.0), -growth), |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
#[path = "scroll_anchor_tests.rs"]
mod tests;
