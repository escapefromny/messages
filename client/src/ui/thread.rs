//! Right pane: thread header, status banner, message bubbles, and composer.

use gpui::{
    Context, Corners, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ObjectFit,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, StyledImage, div,
    img, prelude::FluentBuilder, px,
};

use crate::api::{Conversation, Message};
use crate::title_bar;
use crate::ui::format::format_time_ms;
use crate::ui::{MediaState, MessagesApp};

pub fn render_thread(
    app: &MessagesApp,
    corners: Corners<Pixels>,
    cx: &mut Context<MessagesApp>,
) -> impl IntoElement {
    let p = &app.appearance.palette;
    let active = app.active_conversation();

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .rounded_tr(corners.top_right)
        .rounded_br(corners.bottom_right)
        .bg(p.view_bg)
        .child(render_header(app, active, corners))
        .when_some(render_status_banner(app, cx), |el, banner| el.child(banner))
        .child(render_messages(app, active, cx))
        .when(active.is_some(), |el| el.child(render_composer(app, corners, cx)))
}

fn render_header(
    app: &MessagesApp,
    active: Option<&Conversation>,
    corners: Corners<Pixels>,
) -> impl IntoElement {
    let p = &app.appearance.palette;
    let title = active
        .map(|c| c.display_name().to_owned())
        .unwrap_or_else(|| "Select a conversation".to_owned());
    let badge = active.map(|c| if c.is_rcs { "RCS" } else { "SMS" });

    div()
        .h(title_bar::HEIGHT)
        .px(px(16.0))
        .flex()
        .items_center()
        .justify_between()
        .rounded_tr(corners.top_right)
        .bg(p.headerbar_bg)
        .border_b_1()
        .border_color(p.headerbar_border)
        .on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, _| {
            if event.click_count == 2 {
                title_bar::double_click(window);
            } else {
                window.start_window_move();
            }
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(p.headerbar_fg)
                        .child(title),
                )
                .when_some(badge, |el, label| {
                    el.child(
                        div()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(p.card_hover)
                            .text_size(px(10.5))
                            .text_color(p.muted_fg)
                            .child(label),
                    )
                }),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(p.muted_fg)
                .child(app.health.account.clone()),
        )
}

fn render_status_banner(app: &MessagesApp, cx: &mut Context<MessagesApp>) -> Option<impl IntoElement> {
    let p = &app.appearance.palette;
    let (label, show_takeover, bg, fg) = match app.health.state.as_str() {
        "displaced" => (
            "Messages is open in another window.",
            true,
            p.warning_fg.opacity(0.16),
            p.window_fg,
        ),
        "phone_offline" => (
            "Phone is not responding — sends may fail until it reconnects.",
            false,
            p.warning_fg.opacity(0.16),
            p.window_fg,
        ),
        "auth_expired" => (
            "Session expired — run `messagesd pair` to reconnect.",
            false,
            p.destructive_bg.opacity(0.18),
            p.window_fg,
        ),
        "reconnecting" => (
            "Reconnecting to phone...",
            false,
            p.card_hover,
            p.muted_fg,
        ),
        "unpaired" => (
            "Daemon is unpaired — run `messagesd pair` first.",
            false,
            p.destructive_bg.opacity(0.18),
            p.window_fg,
        ),
        _ => {
            let err = app.error_banner.as_deref()?;
            return Some(
                div()
                    .px(px(16.0))
                    .py(px(8.0))
                    .bg(p.destructive_bg.opacity(0.18))
                    .border_b_1()
                    .border_color(p.card_border)
                    .text_size(px(12.5))
                    .text_color(p.window_fg)
                    .child(err.to_owned())
                    .into_any_element(),
            );
        }
    };

    Some(
        div()
            .px(px(16.0))
            .py(px(8.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .bg(bg)
            .border_b_1()
            .border_color(p.card_border)
            .child(div().text_size(px(12.5)).text_color(fg).child(label))
            .when(show_takeover, |el| {
                el.child(
                    div()
                        .id("use-here-btn")
                        .px(px(12.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .bg(p.accent_bg)
                        .text_color(p.accent_fg)
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.takeover(cx)))
                        .child("Use here"),
                )
            })
            .into_any_element(),
    )
}

fn render_messages(
    app: &MessagesApp,
    active: Option<&Conversation>,
    cx: &mut Context<MessagesApp>,
) -> impl IntoElement {
    let p = &app.appearance.palette;
    let is_group = active.map(|c| c.is_group).unwrap_or(false);
    let msgs = active
        .and_then(|c| app.messages.get(&c.id))
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut bubbles = Vec::with_capacity(msgs.len());
    for msg in msgs.iter().rev() {
        bubbles.push(render_bubble(app, msg, is_group, cx));
    }

    div()
        .id("message-scroll")
        .track_scroll(&app.scroll_handle)
        .flex_1()
        .overflow_y_scroll()
        .px(px(20.0))
        .py(px(14.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .children(bubbles)
        .when(active.is_some() && msgs.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(13.0))
                    .text_color(p.muted_fg)
                    .child("No messages loaded."),
            )
        })
}

fn render_bubble(
    app: &MessagesApp,
    msg: &Message,
    is_group: bool,
    cx: &mut Context<MessagesApp>,
) -> impl IntoElement + use<> {
    let p = &app.appearance.palette;
    let selected = app.selected_message_id.as_deref() == Some(msg.id.as_str());
    let mut bubble_bg = if msg.from_me { p.accent_bg } else { p.card_bg };
    if selected {
        if msg.from_me {
            bubble_bg.l = (bubble_bg.l - 0.09).max(0.0);
        } else if p.is_dark() {
            bubble_bg.l = (bubble_bg.l + 0.08).min(1.0);
        } else {
            bubble_bg.l = (bubble_bg.l - 0.05).max(0.0);
        }
    }
    let bubble_fg = if msg.from_me { p.accent_fg } else { p.view_fg };
    let msg_id_click = msg.id.clone();
    let msg_id_ctx = msg.id.clone();
    let image_url_dbl = crate::ui::context_menu::first_image_url(msg);

    div()
        .w_full()
        .flex()
        .flex_col()
        .when(msg.from_me, |el| el.items_end())
        .when(!msg.from_me, |el| el.items_start())
        .when(is_group && !msg.from_me && !msg.sender_name.is_empty(), |el| {
            el.child(
                div()
                    .mb(px(2.0))
                    .px(px(4.0))
                    .text_size(px(11.0))
                    .text_color(p.muted_fg)
                    .child(msg.sender_name.clone()),
            )
        })
        .child(
            div()
                .id(SharedString::from(format!("msg-{}", msg.id)))
                .max_w(px(520.0))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(12.0))
                .bg(bubble_bg)
                .text_color(bubble_fg)
                .text_size(px(13.5))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.select_message(msg_id_click.clone(), window, cx);
                        if event.click_count == 2
                            && let Some(url) = &image_url_dbl
                        {
                            this.open_image_url(url);
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.open_context_menu(msg_id_ctx.clone(), event.position, window, cx);
                    }),
                )
                .when(!msg.reply_to_id.is_empty(), |el| {
                    let quoted = app
                        .find_message(&msg.reply_to_id)
                        .map(|m| {
                            if !m.text.is_empty() {
                                m.text.clone()
                            } else {
                                "Attachment".to_owned()
                            }
                        })
                        .unwrap_or_else(|| "Original message".to_owned());
                    el.child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .border_l_2()
                            .border_color(if msg.from_me {
                                p.accent_fg.opacity(0.6)
                            } else {
                                p.accent_bg
                            })
                            .bg(if msg.from_me {
                                p.accent_fg.opacity(0.14)
                            } else {
                                p.window_bg.opacity(0.5)
                            })
                            .text_size(px(11.5))
                            .opacity(0.9)
                            .child(quoted),
                    )
                })
                .when(!msg.text.is_empty(), |el| el.child(msg.text.clone()))
                .children(msg.attachments.iter().map(|att| {
                    let label = if att.file_name.is_empty() {
                        format!("[{}]", att.mime_type)
                    } else {
                        format!("Attachment: {}", att.file_name)
                    };
                    if att.mime_type.starts_with("image/") {
                        match app.media.get(&att.url) {
                            Some(MediaState::Ready(image)) => {
                                let (w, h) = fit_image_size(att.width, att.height, 360.0, 320.0);
                                let fallback = label.clone();
                                return img(image.clone())
                                    .id(SharedString::from(format!("att-{}", att.id)))
                                    .w(px(w))
                                    .h(px(h))
                                    .rounded(px(8.0))
                                    .object_fit(ObjectFit::Contain)
                                    .with_fallback(move || {
                                        div()
                                            .text_size(px(12.0))
                                            .opacity(0.9)
                                            .child(fallback.clone())
                                            .into_any_element()
                                    })
                                    .into_any_element();
                            }
                            Some(MediaState::Loading) => {
                                return div()
                                    .text_size(px(12.0))
                                    .opacity(0.85)
                                    .child("Loading image...")
                                    .into_any_element();
                            }
                            _ => {}
                        }
                    }
                    div()
                        .text_size(px(12.0))
                        .opacity(0.9)
                        .child(label)
                        .into_any_element()
                })),
        )
        .when(!msg.reactions.is_empty(), |el| {
            el.child(
                div()
                    .mt(px(2.0))
                    .flex()
                    .gap(px(4.0))
                    .children(msg.reactions.iter().map(|r| {
                        div()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded_full()
                            .bg(p.card_bg)
                            .border_1()
                            .border_color(p.card_border)
                            .text_size(px(11.5))
                            .text_color(p.view_fg)
                            .child(format!("{} {}", r.emoji, r.count))
                    })),
            )
        })
        .child(
            div()
                .mt(px(2.0))
                .px(px(4.0))
                .text_size(px(10.5))
                .text_color(p.muted_fg)
                .child(if msg.from_me && !msg.status.is_empty() && msg.status != "unknown" {
                    format!("{} · {}", format_time_ms(msg.timestamp_ms), msg.status)
                } else {
                    format_time_ms(msg.timestamp_ms)
                }),
        )
}

fn render_composer(
    app: &MessagesApp,
    corners: Corners<Pixels>,
    cx: &mut Context<MessagesApp>,
) -> impl IntoElement {
    let p = &app.appearance.palette;
    let is_empty = app.composer_is_empty(cx);

    div()
        .px(px(16.0))
        .py(px(12.0))
        .rounded_br(corners.bottom_right)
        .border_t_1()
        .border_color(p.headerbar_border)
        .bg(p.headerbar_bg)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .when_some(app.replying_to.as_ref(), |el, target| {
            let who = if target.from_me {
                "yourself".to_owned()
            } else if !target.sender_name.is_empty() {
                target.sender_name.clone()
            } else {
                "message".to_owned()
            };
            let preview = if !target.text.is_empty() {
                target.text.clone()
            } else {
                "Attachment".to_owned()
            };
            el.child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(p.card_bg)
                    .border_l_2()
                    .border_color(p.accent_bg)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(p.muted_fg)
                            .child(format!("Replying to {who}: {preview}")),
                    )
                    .child(
                        div()
                            .id("cancel-reply-btn")
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .text_size(px(12.0))
                            .text_color(p.muted_fg)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.card_hover).text_color(p.window_fg))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_reply(cx)))
                            .child("×"),
                    ),
            )
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(div().flex_1().min_w_0().child(app.composer.clone()))
                .child(
                    div()
                        .id("send-btn")
                        .px(px(14.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(if is_empty { p.card_hover } else { p.accent_bg })
                .text_color(if is_empty { p.muted_fg } else { p.accent_fg })
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| this.send_draft(cx)))
                .child("Send"),
                ),
        )
}

fn fit_image_size(width: i64, height: i64, max_w: f32, max_h: f32) -> (f32, f32) {
    if width <= 0 || height <= 0 {
        return (max_w.min(280.0), max_h.min(220.0));
    }
    let w = width as f32;
    let h = height as f32;
    let scale = (max_w / w).min(max_h / h).min(1.0);
    ((w * scale).round().max(48.0), (h * scale).round().max(48.0))
}
