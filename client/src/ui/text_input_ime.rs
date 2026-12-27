//! `EntityInputHandler` implementation for [`TextInput`].

use std::ops::Range;

use gpui::{Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window, point};

use super::text_input::TextInput;

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.edit.bytes_at(range);
        *adjusted = Some(self.edit.to_utf16(range.clone()));
        self.edit.as_str().get(range).map(str::to_owned)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.edit.to_utf16(self.edit.selected()),
            reversed: self.edit.is_reversed(),
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        Some(self.edit.to_utf16(self.composing.clone()?))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.composing = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|r| self.edit.bytes_at(r))
            .or_else(|| self.composing.take())
            .unwrap_or_else(|| self.edit.selected());
        self.change(|edit| edit.replace(range, text), cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|r| self.edit.bytes_at(r))
            .or_else(|| self.composing.take())
            .unwrap_or_else(|| self.edit.selected());
        let start = range.start;
        self.change(|edit| edit.replace(range, text), cx);
        let end = self.edit.cursor();
        self.composing = (end > start).then_some(start..end);
        if let Some(selected) = selected {
            let before = self.edit.to_utf16(0..start).end;
            let sel = self
                .edit
                .bytes_at(before + selected.start..before + selected.end);
            self.edit.select(sel);
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (line, _) = self.drawn.as_ref()?;
        let range = self.edit.bytes_at(range);
        let at = |idx| bounds.left() + line.x_for_index(idx) - self.scrolled;
        Some(Bounds::from_corners(
            point(at(range.start), bounds.top()),
            point(at(range.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        pt: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let pos = self.position_at(pt);
        Some(self.edit.to_utf16(pos..pos).start)
    }
}
