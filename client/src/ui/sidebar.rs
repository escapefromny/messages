//! Left sidebar rendering the conversation list.

use gpui::{
    Context, Corners, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ObjectFit,
    ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window,
    div, img, prelude::FluentBuilder, px,
};

use gpui_component::input::Input;
use gpui_component::skeleton::Skeleton;

use crate::api::Conversation;
use crate::title_bar;
use crate::ui::format::{avatar_fg, format_sidebar_time, initials, parse_hex_color};
use crate::ui::new_message::{filter_contacts, only_digits, render_contact_row};
use crate::ui::{MediaState, MessagesApp};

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
    let search_raw = app.search_input.read(cx).value().to_string();
    let search_q = search_raw.trim().to_ascii_lowercase();
    let search_digits = only_digits(&search_q);
    let mut rows = Vec::with_capacity(app.conversations.len());
    for conv in &app.conversations {
        if !search_q.is_empty() {
            let name_match = conv.display_name().to_ascii_lowercase().contains(&search_q);
            let preview_match = conv
                .last_message_preview
                .to_ascii_lowercase()
                .contains(&search_q);
            let phone_match = !search_digits.is_empty()
                && conv
                    .participants
                    .iter()
                    .any(|pt| only_digits(&pt.phone).contains(&search_digits));
            if !name_match && !preview_match && !phone_match {
                continue;
            }
        }
        rows.push(render_row(app, conv, cx));
    }
    let contact_rows: Vec<gpui::AnyElement> = if !search_q.is_empty() {
        filter_contacts(&app.contacts, &search_q)
            .into_iter()
            .take(12)
            .map(|c| render_contact_row(app, c, "sb", false, cx))
            .collect()
    } else {
        Vec::new()
    };

    let no_results = rows.is_empty() && contact_rows.is_empty();
    let has_contacts = !contact_rows.is_empty();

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
                .pr(px(10.0))
                .flex()
                .items_center()
                .justify_between()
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
                )
                .child(
                    div()
                        .id("new-message-btn")
                        .w(px(32.0))
                        .h(px(32.0))
                        .rounded(px(7.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(20.0))
                        .line_height(px(20.0))
                        .text_color(if app.composing_new {
                            p.accent_bg
                        } else {
                            p.muted_fg
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(p.card_hover).text_color(p.window_fg))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.start_new_message(window, cx);
                        }))
                        .child("✎"),
                ),
        )
        .child(
            div()
                .px(px(8.0))
                .pt(px(8.0))
                .pb(px(4.0))
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.card_border)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(16.0))
                                .line_height(px(16.0))
                                .text_color(p.muted_fg)
                                .child("⌕"),
                        )
                        .child(
                            div().flex_1().min_w_0().text_size(px(12.5)).child(
                                Input::new(&app.search_input)
                                    .appearance(false)
                                    .bordered(false),
                            ),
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
                .when(app.composing_new, |el| {
                    el.child(
                        div()
                            .w_full()
                            .px(px(10.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .bg(p.accent_bg)
                            .child(
                                div()
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(p.accent_fg.opacity(0.22))
                                    .text_color(p.accent_fg)
                                    .text_size(px(15.0))
                                    .child("+"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(p.accent_fg)
                                    .child("New Message"),
                            ),
                    )
                })
                .children(rows)
                .when(has_contacts, |el| {
                    el.child(
                        div()
                            .px(px(10.0))
                            .pt(px(8.0))
                            .pb(px(2.0))
                            .text_size(px(11.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.muted_fg)
                            .child("Contacts"),
                    )
                    .children(contact_rows)
                })
                .when(no_results && !app.composing_new, |el| {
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
        .child(render_conv_avatar(
            app,
            conv,
            avatar_bg,
            avatar_id,
            avatar_img.map(|(_, img)| img),
        ))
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


fn render_conv_avatar(
    app: &MessagesApp,
    conv: &Conversation,
    avatar_bg: gpui::Hsla,
    avatar_id: SharedString,
    single_img: Option<std::sync::Arc<gpui::Image>>,
) -> gpui::AnyElement {
    let p = &app.appearance.palette;
    if conv.is_group {
        let others: Vec<_> = conv
            .participants
            .iter()
            .filter(|pt| !pt.is_me)
            .take(2)
            .collect();
        if others.len() == 2 {
            let mini = |idx: usize, pt: &crate::api::Participant| -> gpui::AnyElement {
                let bg = parse_hex_color(&pt.avatar_hex, p.accent_bg);
                let cached = (!pt.avatar_url.is_empty())
                    .then(|| match app.media.get(&pt.avatar_url) {
                        Some(MediaState::Ready(img)) => Some(img.clone()),
                        _ => None,
                    })
                    .flatten();
                if let Some(image) = cached {
                    img(image)
                        .id(SharedString::from(format!("grp-av-{}-{idx}", conv.id)))
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded_full()
                        .border_1()
                        .border_color(p.sidebar_bg)
                        .object_fit(ObjectFit::Cover)
                        .into_any_element()
                } else {
                    div()
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded_full()
                        .border_1()
                        .border_color(p.sidebar_bg)
                        .bg(bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(9.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(avatar_fg(bg))
                        .child(initials(if pt.name.is_empty() {
                            &pt.phone
                        } else {
                            &pt.name
                        }))
                        .into_any_element()
                }
            };
            return div()
                .relative()
                .w(px(36.0))
                .h(px(36.0))
                .flex_shrink_0()
                .child(div().absolute().top_0().right_0().child(mini(0, others[0])))
                .child(div().absolute().bottom_0().left_0().child(mini(1, others[1])))
                .into_any_element();
        }
    }
    if let Some(image) = single_img {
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
    }
}
