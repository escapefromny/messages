//! Left sidebar rendering the conversation list.

use gpui::{
    Context, Corners, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ObjectFit,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window,
    div, img, prelude::FluentBuilder, px,
};

use gpui_component::skeleton::Skeleton;

use crate::api::Conversation;
use crate::title_bar;
use crate::ui::{MediaState, MessagesApp};
use crate::ui::format::{avatar_fg, format_sidebar_time, initials, parse_hex_color};

pub fn render_sidebar(
    app: &MessagesApp,
    corners: Corners<Pixels>,
    window: &Window,
    cx: &mut Context<MessagesApp>,
) -> impl IntoElement {
    let p = &app.appearance.palette;
    let buttons = title_bar::left_buttons(window);
    let lights = title_bar::traffic_lights(
        &buttons,
        window.is_window_active(),
        title_bar::mouse_is_inside(window),
        p.muted_fg,
        |window, _| window.remove_window(),
    );
    let mut rows = Vec::with_capacity(app.conversations.len());
    for conv in &app.conversations {
        rows.push(render_row(app, conv, cx));
    }

    div()
        .w(px(app.sidebar_width))
        .flex_shrink_0()
        .h_full()
        .flex()
        .flex_col()
        .rounded_tl(corners.top_left)
        .rounded_bl(corners.bottom_left)
        .bg(p.sidebar_bg)
        .border_r_1()
        .border_color(p.sidebar_border)
        .child(
            div()
                .h(title_bar::HEIGHT)
                .pr(px(14.0))
                .flex()
                .items_center()
                .rounded_tl(corners.top_left)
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
                        .gap(px(4.0))
                        .children(lights)
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(p.headerbar_fg)
                                .child("Messages"),
                        ),
                ),
        )
        .child(
            div()
                .id("conv-list")
                .flex_1()
                .overflow_y_scroll()
                .p(px(6.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(rows)
                .when(app.conversations.is_empty(), |el| {
                    if app.loading {
                        el.children((0..5).map(|_| {
                            div()
                                .w_full()
                                .px(px(10.0))
                                .py(px(8.0))
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(Skeleton::new().w(px(36.0)).h(px(36.0)).rounded_full())
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(Skeleton::new().w(px(140.0)).h(px(12.0)).rounded(px(4.0)))
                                        .child(Skeleton::new().w(px(190.0)).h(px(10.0)).rounded(px(4.0))),
                                )
                        }))
                    } else {
                        el.child(
                            div()
                                .p(px(16.0))
                                .text_size(px(13.0))
                                .text_color(p.muted_fg)
                                .child("No conversations yet."),
                        )
                    }
                }),
        )
}

fn render_row(
    app: &MessagesApp,
    conv: &Conversation,
    cx: &mut Context<MessagesApp>,
) -> impl IntoElement + use<> {
    let p = &app.appearance.palette;
    let selected = app.selected_id.as_deref() == Some(conv.id.as_str());
    let bg = if selected {
        p.sidebar_selected
    } else {
        p.sidebar_bg
    };
    let avatar_bg = parse_hex_color(conv.resolved_avatar_hex(), p.accent_bg);
    let avatar_url = conv.resolved_avatar_url();
    let avatar_img = (!avatar_url.is_empty())
        .then(|| match app.media.get(avatar_url) {
            Some(MediaState::Ready(image)) => Some((avatar_url.to_owned(), image.clone())),
            _ => None,
        })
        .flatten();
    let conv_id = conv.id.clone();

    let avatar_id = SharedString::from(format!("avatar-{conv_id}"));
    let conv_id_click = conv_id.clone();

    div()
        .id(SharedString::from(format!("conv-{conv_id}")))
        .w_full()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .bg(bg)
        .hover(|s| {
            if selected {
                s
            } else {
                s.bg(p.card_hover)
            }
        })
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            this.select_conversation(conv_id_click.clone(), cx);
        }))
        .child(if let Some((_, image)) = avatar_img {
            img(image)
                .id(avatar_id)
                .w(px(36.0))
                .h(px(36.0))
                .rounded_full()
                .flex_shrink_0()
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            div()
                .w(px(36.0))
                .h(px(36.0))
                .rounded_full()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(avatar_bg)
                .text_color(avatar_fg(avatar_bg))
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(initials(conv.display_name()))
                .into_any_element()
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.5))
                                .font_weight(if conv.unread {
                                    gpui::FontWeight::BOLD
                                } else {
                                    gpui::FontWeight::MEDIUM
                                })
                                .text_color(p.sidebar_fg)
                                .child(conv.display_name().to_owned()),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(p.muted_fg)
                                .child(format_sidebar_time(conv.last_message_at_ms)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.0))
                                .text_color(p.muted_fg)
                                .child(conv.last_message_preview.clone()),
                        )
                        .when(conv.unread, |el| {
                            el.child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(p.accent_bg))
                        }),
                ),
        )
}
