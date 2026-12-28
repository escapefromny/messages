//! Right pane: thread header, status banner, and smooth-scrolling message list.

use gpui::{
    Context, Corners, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    Pixels, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::scroll::ScrollableElement;
use gpui_component::skeleton::Skeleton;

use crate::api::Conversation;
use crate::title_bar;
use crate::ui::MessagesApp;
use crate::ui::bubble::render_bubble;
use crate::ui::composer::render_composer;
use crate::ui::format::format_thread_divider;
use crate::ui::new_message::render_new_message_pane;

const TIME_DIVIDER_GAP_MS: i64 = 15 * 60 * 1000;

pub fn render_thread(
    app: &MessagesApp,
    corners: Corners<Pixels>,
    cx: &mut Context<MessagesApp>,
) -> impl IntoElement {
    if app.composing_new {
        return render_new_message_pane(app, corners, cx).into_any_element();
    }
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
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(render_messages(app, active, cx))
                .when(active.is_some(), |el| {
                    el.child(render_composer(app, corners, cx))
                }),
        )
        .into_any_element()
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

fn render_status_banner(
    app: &MessagesApp,
    cx: &mut Context<MessagesApp>,
) -> Option<impl IntoElement> {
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
        "reconnecting" => ("Reconnecting to phone...", false, p.card_hover, p.muted_fg),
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
    let mut items: Vec<gpui::AnyElement> = Vec::with_capacity(msgs.len() * 2);
    let mut prev_ts_ms: Option<i64> = None;
    let total = msgs.len();
    for (idx, msg) in msgs.iter().rev().enumerate() {
        let show_divider = match prev_ts_ms {
            None => msg.timestamp_ms > 0,
            Some(prev) => msg.timestamp_ms - prev >= TIME_DIVIDER_GAP_MS,
        };
        if show_divider {
            items.push(
                div()
                    .w_full()
                    .py(px(6.0))
                    .flex()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(p.muted_fg)
                    .child(format_thread_divider(msg.timestamp_ms))
                    .into_any_element(),
            );
        }
        prev_ts_ms = Some(msg.timestamp_ms);
        if msg.is_system {
            if !msg.text.is_empty() {
                items.push(
                    div()
                        .w_full()
                        .py(px(6.0))
                        .flex()
                        .justify_center()
                        .text_size(px(12.5))
                        .text_color(p.muted_fg)
                        .child(msg.text.clone())
                        .into_any_element(),
                );
            }
            continue;
        }
        let is_last = idx + 1 == total;
        items.push(render_bubble(app, msg, is_group, is_last, cx).into_any_element());
    }

    let inner = div()
        .min_h_full()
        .w_full()
        .flex()
        .flex_col()
        .justify_end()
        .gap(px(8.0))
        .children(items)
        .when(active.is_some() && msgs.is_empty(), |el| {
            let conv = active.expect("checked is_some");
            let loaded = app.messages.contains_key(&conv.id);
            if loaded {
                el.child(
                    div()
                        .text_size(px(13.0))
                        .text_color(p.muted_fg)
                        .child("No messages yet."),
                )
            } else if app.show_thread_skeleton(&conv.id) {
                let rows = [
                    (false, 220.0),
                    (true, 180.0),
                    (false, 260.0),
                    (true, 140.0),
                    (false, 200.0),
                    (true, 240.0),
                ];
                el.children(rows.into_iter().map(|(from_me, width)| {
                    div()
                        .w_full()
                        .flex()
                        .when(from_me, |d| d.justify_end())
                        .when(!from_me, |d| d.justify_start())
                        .child(
                            Skeleton::new()
                                .w(px(width))
                                .h(px(36.0))
                                .rounded(px(12.0))
                                .bg(p.card_bg),
                        )
                }))
            } else {
                el
            }
        });

    div()
        .id("message-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&app.scroll_handle)
        .vertical_scrollbar(&app.scroll_handle)
        .px(px(20.0))
        .pt(px(14.0))
        .pb(px(92.0))
        .child(inner)
}
