//! Right pane: thread header, status banner, and `gpui_component::message_scroller`.

use gpui::{
    Context, Corners, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    Pixels, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::message_scroller::MessageScroller;

use crate::api::Conversation;
use crate::title_bar;
use crate::ui::MessagesApp;
use crate::ui::bubble::render_bubble;
use crate::ui::composer::render_composer;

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
    let is_empty = active
        .and_then(|c| app.messages.get(&c.id))
        .is_none_or(Vec::is_empty);
    if is_empty {
        return div()
            .flex_1()
            .px(px(20.0))
            .py(px(14.0))
            .text_size(px(13.0))
            .text_color(p.muted_fg)
            .when(active.is_some(), |el| el.child("No messages loaded."))
            .into_any_element();
    }

    let entity = cx.entity();
    div()
        .flex_1()
        .min_h_0()
        .child(
            MessageScroller::new(
                "message-scroll",
                app.scroller.clone(),
                move |ix, _window, cx| {
                    entity.update(cx, |this, cx| {
                        let Some(conv) = this.active_conversation() else {
                            return div().into_any_element();
                        };
                        let is_group = conv.is_group;
                        let Some(msgs) = this.messages.get(&conv.id) else {
                            return div().into_any_element();
                        };
                        let Some(msg) = msgs.iter().rev().nth(ix).cloned() else {
                            return div().into_any_element();
                        };
                        div()
                            .px(px(20.0))
                            .py(px(4.0))
                            .child(render_bubble(this, &msg, is_group, cx))
                            .into_any_element()
                    })
                },
            )
            .scrollbar(true)
            .jump_button(true)
            .with_bottom_fade(p.view_bg),
        )
        .into_any_element()
}
