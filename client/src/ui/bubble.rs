//! Message bubble rendering using `gpui_component::message` and `gpui_component::bubble`.

use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ObjectFit,
    ParentElement, SharedString, Styled, StyledImage, div, img, prelude::FluentBuilder, px,
};
use gpui_component::bubble::{Bubble, BubbleContent, BubbleVariant};
use gpui_component::message::{
    Message as KitMessage, MessageAlignment, MessageContent, MessageFooter, MessageHeader,
};

use crate::api::Message;
use crate::ui::context_menu;
use crate::ui::format::{avatar_fg, format_clock_time, initials, parse_hex_color};
use crate::ui::links;
use crate::ui::{MediaState, MessagesApp};

pub fn render_bubble(
    app: &MessagesApp,
    msg: &Message,
    is_group: bool,
    is_last: bool,
    cx: &mut Context<MessagesApp>,
) -> impl IntoElement + use<> {
    let p = &app.appearance.palette;
    let selected = app.selected_message_id.as_deref() == Some(msg.id.as_str());
    let alignment = if msg.from_me {
        MessageAlignment::End
    } else {
        MessageAlignment::Start
    };
    let variant = if msg.from_me {
        BubbleVariant::Filled
    } else {
        BubbleVariant::Secondary
    };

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
    let bubble_fg = if msg.from_me { p.accent_fg } else { p.window_fg };
    let msg_id_click = msg.id.clone();
    let msg_id_ctx = msg.id.clone();
    let image_url_dbl = context_menu::first_image_url(msg);
    let reply_card = (!msg.reply_to_id.is_empty()).then(|| render_reply_card(app, msg));

    let inner = div()
        .id(SharedString::from(format!("msg-{}", msg.id)))
        .max_w(px(520.0))
        .rounded(px(12.0))
        .overflow_hidden()
        .bg(bubble_bg)
        .text_color(bubble_fg)
        .text_size(px(13.5))
        .flex()
        .flex_col()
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
        .when_some(reply_card, |el, card| el.child(card))
        .child(
            div()
                .px(px(12.0))
                .py(px(8.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .when(!msg.text.is_empty(), |el| {
                    let link_color = if msg.from_me { p.accent_fg } else { p.accent_text };
                    el.child(links::render_linkified_text(&msg.id, &msg.text, link_color))
                })
                .when_some(links::render_link_preview_card(app, msg), |el, card| {
                    el.child(card)
                })
                .children(render_attachments(app, msg)),
        );

    let bubble = Bubble::new()
        .alignment(alignment)
        .with_variant(variant)
        .content(BubbleContent::new().p(px(0.0)).child(inner));

    let mut kit_msg = KitMessage::new()
        .id(SharedString::from(format!("kit-msg-{}", msg.id)))
        .alignment(alignment)
        .content(MessageContent::new().bubble(bubble));

    if is_group && !msg.from_me && !msg.sender_name.is_empty() {
        kit_msg = kit_msg.header(
            MessageHeader::new().child(
                div()
                    .text_size(px(11.0))
                    .text_color(p.muted_fg)
                    .child(msg.sender_name.clone()),
            ),
        );
    }

    let show_meta = is_last
        || selected
        || (msg.from_me && matches!(msg.status.as_str(), "sending" | "failed"));
    let has_reactions = !msg.reactions.is_empty();
    if !show_meta && !has_reactions {
        return wrap_group_avatar(app, msg, is_group, kit_msg.into_any_element());
    }

    let footer_label = if msg.from_me && !msg.status.is_empty() && msg.status != "unknown" {
        format!("{} · {}", format_clock_time(msg.timestamp_ms), msg.status)
    } else {
        format_clock_time(msg.timestamp_ms)
    };
    let footer = MessageFooter::new().child(
        div()
            .flex()
            .flex_col()
            .when(msg.from_me, |el| el.items_end())
            .when(!msg.from_me, |el| el.items_start())
            .gap(px(2.0))
            .when(has_reactions, |el| {
                el.child(
                    div()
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
                                .text_color(p.window_fg)
                                .child(format!("{} {}", r.emoji, r.count))
                        })),
                )
            })
            .when(show_meta, |el| {
                el.child(
                    div()
                        .text_size(px(10.5))
                        .text_color(p.muted_fg)
                        .child(footer_label),
                )
            }),
    );
    wrap_group_avatar(app, msg, is_group, kit_msg.footer(footer).into_any_element())
}

fn wrap_group_avatar(
    app: &MessagesApp,
    msg: &Message,
    is_group: bool,
    content: gpui::AnyElement,
) -> gpui::AnyElement {
    if !is_group || msg.from_me {
        return content;
    }
    let p = &app.appearance.palette;
    let sender = app
        .active_conversation()
        .and_then(|c| c.participants.iter().find(|pt| pt.id == msg.sender_id));
    let av_url = sender.map(|pt| pt.avatar_url.as_str()).unwrap_or("");
    let av_hex = sender.map(|pt| pt.avatar_hex.as_str()).unwrap_or("");
    let av_bg = parse_hex_color(av_hex, p.accent_bg);
    let av_img = (!av_url.is_empty())
        .then(|| match app.media.get(av_url) {
            Some(MediaState::Ready(image)) => Some(image.clone()),
            _ => None,
        })
        .flatten();
    let avatar_el = if let Some(image) = av_img {
        img(image)
            .id(SharedString::from(format!("grp-msg-av-{}", msg.id)))
            .w(px(26.0))
            .h(px(26.0))
            .rounded_full()
            .flex_shrink_0()
            .object_fit(ObjectFit::Cover)
            .into_any_element()
    } else {
        div()
            .w(px(26.0))
            .h(px(26.0))
            .rounded_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(av_bg)
            .text_color(avatar_fg(av_bg))
            .text_size(px(10.0))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(initials(&msg.sender_name))
            .into_any_element()
    };
    div()
        .flex()
        .items_end()
        .gap(px(8.0))
        .child(avatar_el)
        .child(content)
        .into_any_element()
}

fn render_reply_card(app: &MessagesApp, msg: &Message) -> impl IntoElement {
    let p = &app.appearance.palette;
    let original = app.find_message(&msg.reply_to_id);
    let author = match original {
        Some(orig) if orig.from_me => "You".to_owned(),
        Some(orig) if !orig.sender_name.is_empty() => orig.sender_name.clone(),
        Some(_) => app
            .active_conversation()
            .map(|c| c.display_name().to_owned())
            .unwrap_or_else(|| "Original".to_owned()),
        None => String::new(),
    };
    let thumb = original
        .and_then(context_menu::first_image_url)
        .and_then(|url| match app.media.get(&url) {
            Some(MediaState::Ready(image)) => Some((url, image.clone())),
            _ => None,
        });
    let has_media = original.is_some_and(|o| !o.attachments.is_empty());
    let preview = match original {
        Some(orig) if !orig.text.is_empty() => orig.text.clone(),
        Some(_) if has_media => "Image".to_owned(),
        _ => "Original message".to_owned(),
    };

    let mut header_bg = p.card_bg;
    if p.is_dark() {
        header_bg.l = (header_bg.l + 0.04).min(1.0);
    } else {
        header_bg.l = (header_bg.l - 0.03).max(0.0);
    }

    div()
        .px(px(10.0))
        .py(px(8.0))
        .bg(header_bg)
        .border_b_1()
        .border_color(p.row_separator)
        .flex()
        .items_center()
        .gap(px(8.0))
        .when_some(thumb, |el, (url, image)| {
            el.child(
                img(image)
                    .id(SharedString::from(format!("reply-thumb-{}-{url}", msg.id)))
                    .w(px(36.0))
                    .h(px(36.0))
                    .rounded(px(6.0))
                    .flex_shrink_0()
                    .object_fit(ObjectFit::Cover),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .when(!author.is_empty(), |el| {
                    el.child(
                        div()
                            .truncate()
                            .text_size(px(11.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.window_fg)
                            .child(author),
                    )
                })
                .child(
                    div()
                        .max_w(px(260.0))
                        .truncate()
                        .text_size(px(12.0))
                        .text_color(if has_media && preview == "Image" {
                            p.muted_fg
                        } else {
                            p.window_fg.opacity(0.9)
                        })
                        .when(has_media && preview == "Image", |el| el.italic())
                        .child(preview),
                ),
        )
}

fn render_attachments(app: &MessagesApp, msg: &Message) -> Vec<gpui::AnyElement> {
    msg.attachments
        .iter()
        .map(|att| {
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
                        let (w, h) = fit_image_size(att.width, att.height, 360.0, 320.0);
                        return div()
                            .w(px(w))
                            .h(px(h))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.0))
                            .opacity(0.65)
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
        })
        .collect()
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
