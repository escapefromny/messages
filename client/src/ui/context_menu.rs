//! Right-click message context menu and external image preview helper.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use gpui::{
    Context, ImageFormat, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels,
    Point, SharedString, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};

use crate::api::Message;
use crate::ui::MessagesApp;

const QUICK_REACTIONS: &[&str] = &["❤️", "👍", "👎", "😂", "😮", "❗", "❓"];

#[derive(Debug, Clone)]
pub(crate) struct ContextMenuState {
    pub(crate) message_id: String,
    pub(crate) position: Point<Pixels>,
}

/// Renders the floating message context menu overlay when one is open.
pub fn render_context_menu(app: &MessagesApp, cx: &mut Context<MessagesApp>) -> Option<impl IntoElement> {
    let menu = app.context_menu.as_ref()?;
    let msg = app.find_message(&menu.message_id)?;
    let p = &app.appearance.palette;
    let msg_id = msg.id.clone();
    let copy_text = msg.text.clone();
    let has_text = !copy_text.is_empty();
    let image_url = first_image_url(msg);
    let has_image = image_url.is_some();

    let left = (menu.position.x - px(40.0)).max(px(16.0));
    let top = (menu.position.y - px(40.0)).max(px(16.0));

    let reaction_items = QUICK_REACTIONS.iter().map(|emoji| {
        let emoji_str = (*emoji).to_owned();
        let target_id = msg_id.clone();
        div()
            .id(SharedString::from(format!("react-{target_id}-{emoji_str}")))
            .w(px(30.0))
            .h(px(30.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(16.0))
            .cursor_pointer()
            .hover(|s| s.bg(p.card_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.react_to_message(target_id.clone(), emoji_str.clone(), cx);
            }))
            .child(*emoji)
    });

    Some(
        div()
            .absolute()
            .inset_0()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.close_context_menu(cx);
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| {
                this.close_context_menu(cx);
            }))
            .child(
                div()
                    .absolute()
                    .left(left)
                    .top(top)
                    .min_w(px(236.0))
                    .p(px(6.0))
                    .rounded(px(12.0))
                    .bg(p.popover_bg)
                    .border_1()
                    .border_color(p.popover_border)
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .px(px(4.0))
                            .py(px(4.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(2.0))
                            .border_b_1()
                            .border_color(p.popover_border)
                            .children(reaction_items),
                    )
                    .child({
                        let reply_msg = msg.clone();
                        div()
                            .id("ctx-reply")
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .text_size(px(13.0))
                            .text_color(p.popover_fg)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.accent_bg).text_color(p.accent_fg))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_reply(reply_msg.clone(), window, cx);
                            }))
                            .child("Reply...")
                    })
                    .when(has_text, |el| {
                        let text = copy_text.clone();
                        el.child(
                            div()
                                .id("ctx-copy")
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .text_size(px(13.0))
                                .text_color(p.popover_fg)
                                .cursor_pointer()
                                .hover(|s| s.bg(p.accent_bg).text_color(p.accent_fg))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        text.clone(),
                                    ));
                                    this.close_context_menu(cx);
                                }))
                                .child("Copy"),
                        )
                    })
                    .when(has_image, |el| {
                        let url = image_url.clone().unwrap_or_default();
                        el.child(
                            div()
                                .id("ctx-open-image")
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .text_size(px(13.0))
                                .text_color(p.popover_fg)
                                .cursor_pointer()
                                .hover(|s| s.bg(p.accent_bg).text_color(p.accent_fg))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_image_url(&url);
                                    this.close_context_menu(cx);
                                }))
                                .child("Open Image"),
                        )
                    })
                    .child(div().my(px(2.0)).h(px(1.0)).bg(p.popover_border))
                    .child({
                        let del_id = msg_id.clone();
                        div()
                            .id("ctx-delete")
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .text_size(px(13.0))
                            .text_color(p.destructive_bg)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.destructive_bg).text_color(p.destructive_fg))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.delete_message(del_id.clone(), cx);
                            }))
                            .child("Delete")
                    }),
            ),
    )
}

pub fn first_image_url(msg: &Message) -> Option<String> {
    msg.attachments
        .iter()
        .find(|a| a.mime_type.starts_with("image/") && !a.url.is_empty())
        .map(|a| a.url.clone())
}

/// Writes image bytes to a temp file and opens it in the system's default viewer.
pub fn open_bytes_externally(url: &str, format: ImageFormat, bytes: &[u8]) {
    let ext = format.extension();
    let hash = fnv1a(url.as_bytes());
    let path: PathBuf = std::env::temp_dir().join(format!("efny-messages-{hash:016x}.{ext}"));
    if fs::write(&path, bytes).is_ok() {
        let _ = Command::new("xdg-open").arg(&path).spawn();
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}
