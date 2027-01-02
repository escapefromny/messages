//! Right pane: thread header, status banner, and smooth-scrolling message list.

use gpui::{
    AnyElement, Context, Corners, ExternalPaths, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::scroll::ScrollableElement;
use gpui_component::skeleton::Skeleton;

use crate::api::Conversation;
use crate::title_bar;
use crate::ui::MessagesApp;
use crate::ui::anchored_rows::AnchoredRows;
use crate::ui::attachment_tray::{self, render_drop_hint};
use crate::ui::bubble::render_bubble;
use crate::ui::composer::render_composer;
use crate::ui::updates::{BannerTone, status_banner_spec};
use crate::ui::format::format_thread_divider;
use crate::ui::new_message::render_new_message_pane;
use crate::ui::typing::render_typing;

const TIME_DIVIDER_GAP_MS: i64 = 15 * 60 * 1000;

pub fn render_thread(
    app: &MessagesApp,
    corners: Corners<Pixels>,
    window: &Window,
    cx: &mut Context<MessagesApp>,
) -> impl IntoElement {
    let p = &app.appearance.palette;
    let ends = efnyui::buttons::Ends::of(window, cx);
    let lights = title_bar::window_buttons(&ends.right, p.is_dark(), window);
    if app.composing_new {
        return render_new_message_pane(app, corners, lights, cx).into_any_element();
    }
    let active = app.active_conversation();

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .rounded_tr(corners.top_right)
        .rounded_br(corners.bottom_right)
        .bg(p.window_bg)
        .child(render_header(app, active, corners, lights))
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
                    el.on_drop(cx.listener(|this, dropped: &ExternalPaths, window, cx| {
                        this.attach_files(dropped.paths().to_vec(), window, cx);
                    }))
                    .child(render_composer(app, corners, cx))
                    .child(render_drop_hint(app))
                }),
        )
        .into_any_element()
}

fn render_header(
    app: &MessagesApp,
    active: Option<&Conversation>,
    corners: Corners<Pixels>,
    lights: Option<AnyElement>,
) -> impl IntoElement {
    let p = &app.appearance.palette;
    let title = active
        .map(|c| c.display_name().to_owned())
        .unwrap_or_else(|| "Select a conversation".to_owned());
    let badge = active.map(|c| if c.is_rcs { "RCS" } else { "SMS" });

    div()
        .h(title_bar::HEIGHT)
        .pl(px(16.0))
        .pr(title_bar::right_inset(lights.is_some()))
        .flex()
        .items_center()
        .justify_between()
        .rounded_tr(corners.top_right)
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
                        .text_color(p.title_fg)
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
                .flex()
                .items_center()
                .gap(px(10.0))
                .text_size(px(11.5))
                .text_color(p.muted_fg)
                .child(app.health.account.clone())
                .children(lights),
        )
}

fn render_status_banner(
    app: &MessagesApp,
    cx: &mut Context<MessagesApp>,
) -> Option<impl IntoElement> {
    let p = &app.appearance.palette;
    let Some(spec) = status_banner_spec(&app.health.state) else {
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
    };
    let (bg, fg) = match spec.tone {
        BannerTone::Warning => (p.warning_fg.opacity(0.16), p.window_fg),
        BannerTone::Destructive => (p.destructive_bg.opacity(0.18), p.window_fg),
        BannerTone::Neutral => (p.card_hover, p.muted_fg),
    };
    let label = spec.label;
    let show_takeover = spec.show_takeover;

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
    let mut rows = AnchoredRows::new(&app.scroll_anchor, &app.scroll_handle)
        .min_h_full()
        .w_full()
        .flex()
        .flex_col()
        .justify_end()
        .gap(px(8.0));
    let mut prev_ts_ms: Option<i64> = None;
    let total = msgs.len();
    for (idx, msg) in msgs.iter().rev().enumerate() {
        let show_divider = match prev_ts_ms {
            None => msg.timestamp_ms > 0,
            Some(prev) => msg.timestamp_ms - prev >= TIME_DIVIDER_GAP_MS,
        };
        if show_divider {
            rows.push_unanchored(
                div()
                    .w_full()
                    .py(px(6.0))
                    .flex()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(p.muted_fg)
                    .child(format_thread_divider(msg.timestamp_ms)),
            );
        }
        prev_ts_ms = Some(msg.timestamp_ms);
        if msg.is_system {
            if !msg.text.is_empty() {
                rows.push(
                    &msg.id,
                    div()
                        .w_full()
                        .py(px(6.0))
                        .flex()
                        .justify_center()
                        .text_size(px(12.5))
                        .text_color(p.muted_fg)
                        .child(msg.text.clone()),
                );
            }
            continue;
        }
        let is_last = idx + 1 == total;
        rows.push(&msg.id, render_bubble(app, msg, is_group, is_last, cx));
    }

    if let Some(conv) = active
        && msgs.is_empty()
    {
        if app.messages.contains_key(&conv.id) {
            rows.push_unanchored(
                div()
                    .text_size(px(13.0))
                    .text_color(p.muted_fg)
                    .child("No messages yet."),
            );
        } else if app.show_thread_skeleton(&conv.id) {
            for (from_me, width) in [
                (false, 220.0),
                (true, 180.0),
                (false, 260.0),
                (true, 140.0),
                (false, 200.0),
                (true, 240.0),
            ] {
                rows.push_unanchored(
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
                        ),
                );
            }
        }
    }

    if let Some(bubble) = active.and_then(|conv| render_typing(app, conv)) {
        rows.push_unanchored(bubble);
    }

    div()
        .id("message-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&app.scroll_handle)
        .vertical_scrollbar(&app.scroll_handle)
        .px(px(20.0))
        .pt(px(14.0))
        .pb(px(92.0 + attachment_tray::height(app)))
        .child(rows)
}
