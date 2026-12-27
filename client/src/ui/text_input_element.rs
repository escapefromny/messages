//! GPUI `Element` rendering for multi-line [`TextInput`]: line shaping, selection, cursor, and IME binding.

use gpui::{
    App, Bounds, ContentMask, Element, ElementId, ElementInputHandler, Entity, GlobalElementId,
    Hsla, InspectorElementId, LayoutId, PaintQuad, Pixels, ShapedLine, SharedString, Style,
    TextAlign, TextRun, UnderlineStyle, Window, fill, point, px, relative, size,
};

use super::text_input::TextInput;

pub const LINE_HEIGHT: Pixels = px(20.0);
const CURSOR_WIDTH: Pixels = px(1.5);

pub struct TextInputElement {
    pub input: Entity<TextInput>,
}

struct PreparedLine {
    shaped: ShapedLine,
    start: usize,
    end: usize,
}

pub struct PreparedInput {
    lines: Vec<PreparedLine>,
    selections: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
    first_line: Option<ShapedLine>,
}

impl Element for TextInputElement {
    type RequestLayoutState = ();
    type PrepaintState = PreparedInput;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let count = self.input.read(cx).text().split('\n').count().max(1);
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = (LINE_HEIGHT * count as f32).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> PreparedInput {
        let input = self.input.read(cx);
        let palette = input.palette;
        let full = input.text();
        let empty = full.is_empty();
        let style = window.text_style();
        let font = style.font();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let focused = input.focus_handle.is_focused(window);
        let selected = input.edit.selected();
        let cursor_idx = input.edit.cursor();
        let composing = input.composing.clone().unwrap_or_default();

        let make_runs = |len: usize, line_start: usize, color: Hsla| -> Vec<TextRun> {
            let line_end = line_start + len;
            let comp_start = composing.start.clamp(line_start, line_end) - line_start;
            let comp_end = composing.end.clamp(line_start, line_end) - line_start;
            let run = |rlen: usize, is_comp: bool| TextRun {
                len: rlen,
                font: font.clone(),
                color,
                background_color: None,
                underline: is_comp.then_some(UnderlineStyle {
                    thickness: px(1.0),
                    color: Some(color),
                    wavy: false,
                }),
                strikethrough: None,
            };
            [
                run(comp_start, false),
                run(comp_end.saturating_sub(comp_start), true),
                run(len.saturating_sub(comp_end), false),
            ]
            .into_iter()
            .filter(|r| r.len > 0)
            .collect()
        };

        let mut lines = Vec::new();
        let mut selections = Vec::new();
        let mut cursor = None;

        if empty {
            let text: SharedString = input.placeholder.clone();
            let runs = make_runs(text.len(), 0, palette.muted_fg);
            let shaped = window
                .text_system()
                .shape_line(text, font_size, &runs, None);
            if focused {
                let area = Bounds::new(
                    point(bounds.left(), bounds.top() + px(2.0)),
                    size(CURSOR_WIDTH, LINE_HEIGHT - px(4.0)),
                );
                cursor = Some(fill(area, palette.accent_bg));
            }
            lines.push(PreparedLine {
                shaped: shaped.clone(),
                start: 0,
                end: 0,
            });
            return PreparedInput {
                lines,
                selections,
                cursor,
                first_line: Some(shaped),
            };
        }

        let mut offset = 0usize;
        for (row, seg) in full.split('\n').enumerate() {
            let start = offset;
            let end = start + seg.len();
            offset = end + 1;
            let text: SharedString = seg.to_owned().into();
            let runs = make_runs(text.len(), start, palette.window_fg);
            let shaped = window
                .text_system()
                .shape_line(text, font_size, &runs, None);
            let top = bounds.top() + LINE_HEIGHT * row as f32;

            if focused && !selected.is_empty() && selected.start <= end && selected.end >= start {
                let sel_s = selected.start.clamp(start, end) - start;
                let sel_e = selected.end.clamp(start, end) - start;
                if sel_e > sel_s {
                    let area = Bounds::from_corners(
                        point(bounds.left() + shaped.x_for_index(sel_s), top),
                        point(bounds.left() + shaped.x_for_index(sel_e), top + LINE_HEIGHT),
                    );
                    selections.push(fill(area, palette.accent_bg.opacity(0.35)));
                }
            }
            if focused && selected.is_empty() && cursor_idx >= start && cursor_idx <= end {
                let cx_pos = shaped.x_for_index(cursor_idx - start);
                let area = Bounds::new(
                    point(bounds.left() + cx_pos, top + px(2.0)),
                    size(CURSOR_WIDTH, LINE_HEIGHT - px(4.0)),
                );
                cursor = Some(fill(area, palette.accent_bg));
            }

            lines.push(PreparedLine { shaped, start, end });
        }

        let first_line = lines.first().map(|l| l.shaped.clone());
        PreparedInput {
            lines,
            selections,
            cursor,
            first_line,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepared: &mut PreparedInput,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        let handler = ElementInputHandler::new(bounds, self.input.clone());
        window.handle_input(&focus_handle, handler, cx);

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for sel in prepared.selections.drain(..) {
                window.paint_quad(sel);
            }
            for (row, line) in prepared.lines.iter().enumerate() {
                let origin = point(bounds.left(), bounds.top() + LINE_HEIGHT * row as f32);
                let _ = line
                    .shaped
                    .paint(origin, LINE_HEIGHT, TextAlign::Left, None, window, cx);
            }
            if let Some(cursor) = prepared.cursor.take() {
                window.paint_quad(cursor);
            }
        });
        self.input.update(cx, |input, _| {
            input.scrolled = px(0.0);
            input.drawn = prepared.first_line.take().map(|l| (l, bounds));
        });
    }
}
