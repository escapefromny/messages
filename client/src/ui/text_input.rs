//! Single-line libadwaita text input entity with clipboard, selection, and Enter submission.

use std::ops::Range;

use gpui::{
    Bounds, ClipboardItem, Context, EventEmitter, FocusHandle, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    Render, ShapedLine, SharedString, Styled, Window, div, prelude::*, px,
};

use super::text_edit::{EditText, Motion};
use super::text_input_element::TextInputElement;
use crate::adwaita::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextInputEvent {
    Changed,
    Submit,
}

pub struct TextInput {
    id: SharedString,
    pub(super) focus_handle: FocusHandle,
    pub(super) edit: EditText,
    pub(super) placeholder: SharedString,
    pub(super) palette: Palette,
    pub(super) composing: Option<Range<usize>>,
    dragging: bool,
    pub(super) scrolled: Pixels,
    pub(super) drawn: Option<(ShapedLine, Bounds<Pixels>)>,
}

impl std::fmt::Debug for TextInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextInput")
            .field("id", &self.id)
            .field("text", &self.edit.as_str())
            .finish()
    }
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl TextInput {
    pub fn new(
        id: &'static str,
        placeholder: &'static str,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            id: id.into(),
            focus_handle: cx.focus_handle(),
            edit: EditText::default(),
            placeholder: placeholder.into(),
            palette,
            composing: None,
            dragging: false,
            scrolled: px(0.0),
            drawn: None,
        }
    }

    pub fn text(&self) -> &str {
        self.edit.as_str()
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.edit = EditText::default();
        self.scrolled = px(0.0);
        cx.notify();
    }

    pub fn set_palette(&mut self, palette: Palette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub(super) fn change(&mut self, f: impl FnOnce(&mut EditText), cx: &mut Context<Self>) {
        let before = self.edit.as_str().to_owned();
        f(&mut self.edit);
        if self.edit.as_str() != before {
            cx.emit(TextInputEvent::Changed);
        }
        cx.notify();
    }

    fn copy(&self, cx: &mut Context<Self>) -> bool {
        let text = self.edit.selected_text();
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        }
        !text.is_empty()
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.change(|edit| edit.insert(&text), cx);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.composing.is_some() {
            return;
        }
        let mods = event.keystroke.modifiers;
        let shift = mods.shift;
        let ctrl = mods.control || mods.platform;
        let left = if ctrl { Motion::WordLeft } else { Motion::Left };
        let right = if ctrl {
            Motion::WordRight
        } else {
            Motion::Right
        };

        match event.keystroke.key.as_str() {
            "enter" => {
                cx.emit(TextInputEvent::Submit);
                cx.stop_propagation();
            }
            "left" => {
                self.change(|e| e.go(left, shift), cx);
                cx.stop_propagation();
            }
            "right" => {
                self.change(|e| e.go(right, shift), cx);
                cx.stop_propagation();
            }
            "home" => {
                self.change(|e| e.go(Motion::Start, shift), cx);
                cx.stop_propagation();
            }
            "end" => {
                self.change(|e| e.go(Motion::End, shift), cx);
                cx.stop_propagation();
            }
            "backspace" => {
                self.change(|e| e.delete(left), cx);
                cx.stop_propagation();
            }
            "delete" => {
                self.change(|e| e.delete(right), cx);
                cx.stop_propagation();
            }
            "a" if ctrl => {
                self.change(EditText::select_all, cx);
                cx.stop_propagation();
            }
            "c" if ctrl => {
                self.copy(cx);
                cx.stop_propagation();
            }
            "x" if ctrl => {
                if self.copy(cx) {
                    self.change(|e| e.insert(""), cx);
                }
                cx.stop_propagation();
            }
            "v" if ctrl => {
                self.paste(cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    pub(super) fn position_at(&self, pt: Point<Pixels>) -> usize {
        self.drawn.as_ref().map_or(0, |(line, bounds)| {
            line.closest_index_for_x(pt.x - bounds.left() + self.scrolled)
        })
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        window.prevent_default();
        cx.stop_propagation();
        let pos = self.position_at(event.position);
        self.dragging = event.click_count < 2;
        self.edit.move_to(pos, event.modifiers.shift);
        match event.click_count {
            0 | 1 => {}
            2 => {
                self.edit.go(Motion::WordLeft, false);
                self.edit.go(Motion::WordRight, true);
            }
            _ => self.edit.select_all(),
        }
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.dragging && event.pressed_button == Some(MouseButton::Left) {
            let pos = self.position_at(event.position);
            self.edit.move_to(pos, true);
            cx.notify();
        }
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.dragging = false;
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let border = if focused {
            self.palette.accent_bg
        } else {
            self.palette.input_border
        };
        div()
            .id(self.id.clone())
            .key_context("TextInput")
            .track_focus(&self.focus_handle)
            .flex()
            .items_center()
            .flex_1()
            .min_w_0()
            .h(px(30.0))
            .px(px(9.0))
            .rounded(px(6.0))
            .bg(self.palette.input_bg)
            .border_1()
            .border_color(border)
            .text_size(px(12.5))
            .cursor_text()
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .child(TextInputElement { input: cx.entity() })
    }
}
