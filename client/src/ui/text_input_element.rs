//! GPUI `Element` rendering for [`TextInput`]: line shaping, selection, cursor, and IME binding.

use gpui::{
    App, Bounds, ContentMask, Element, ElementId, ElementInputHandler, Entity, GlobalElementId,
    Hsla, InspectorElementId, LayoutId, PaintQuad, Pixels, ShapedLine, SharedString, Style,
    TextAlign, TextRun, UnderlineStyle, Window, fill, point, px, relative, size,
};

use super::text_input::TextInput;

const FIELD_HEIGHT: Pixels = px(20.0);
const CURSOR_WIDTH: Pixels = px(1.5);

pub struct TextInputElement {
    pub input: Entity<TextInput>,
}

pub struct PreparedInput {
    line: ShapedLine,
    selection: Option<PaintQuad>,
    cursor: Option<PaintQuad>,
    scrolled: Pixels,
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
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = FIELD_HEIGHT.into();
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
        let empty = input.text().is_empty();
        let (text, color): (SharedString, Hsla) = if empty {
            (input.placeholder.clone(), palette.muted_fg)
        } else {
            (input.text().to_owned().into(), palette.window_fg)
        };
        let style = window.text_style();
        let run = |len: usize, composing: bool| TextRun {
            len,
            font: style.font(),
            color,
            background_color: None,
            underline: composing.then_some(UnderlineStyle {
                thickness: px(1.0),
                color: Some(color),
                wavy: false,
            }),
            strikethrough: None,
        };
        let composing = input.composing.clone().unwrap_or_default();
        let runs: Vec<_> = [
            run(composing.start, false),
            run(composing.len(), true),
            run(text.len().saturating_sub(composing.end), false),
        ]
        .into_iter()
        .filter(|r| r.len > 0)
        .collect();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(text, font_size, &runs, None);

        let x = |idx: usize| {
            if empty {
                px(0.0)
            } else {
                line.x_for_index(idx)
            }
        };
        let cursor_x = x(input.edit.cursor());
        let furthest = (x(input.text().len()) + CURSOR_WIDTH - bounds.size.width).max(px(0.0));
        let scrolled = input
            .scrolled
            .min(cursor_x)
            .max(cursor_x + CURSOR_WIDTH - bounds.size.width)
            .clamp(px(0.0), furthest);

        let focused = input.focus_handle.is_focused(window);
        let selected = input.edit.selected();
        let left = bounds.left() - scrolled;
        let selection = (focused && !selected.is_empty()).then(|| {
            let area = Bounds::from_corners(
                point(left + x(selected.start), bounds.top()),
                point(left + x(selected.end), bounds.bottom()),
            );
            fill(area, palette.accent_bg.opacity(0.35))
        });
        let cursor = (focused && selected.is_empty()).then(|| {
            let origin = point(left + cursor_x, bounds.top() + px(2.0));
            let area = Bounds::new(origin, size(CURSOR_WIDTH, bounds.size.height - px(4.0)));
            fill(area, palette.accent_bg)
        });
        PreparedInput {
            line,
            selection,
            cursor,
            scrolled,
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
            if let Some(selection) = prepared.selection.take() {
                window.paint_quad(selection);
            }
            let origin = point(bounds.left() - prepared.scrolled, bounds.top());
            let _ = prepared.line.paint(
                origin,
                bounds.size.height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
            if let Some(cursor) = prepared.cursor.take() {
                window.paint_quad(cursor);
            }
        });
        self.input.update(cx, |input, _| {
            input.scrolled = prepared.scrolled;
            input.drawn = Some((prepared.line.clone(), bounds));
        });
    }
}
