//! Bottom message composer with optional reply preview bar and Send button.

use gpui::{
    Context, Corners, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};

use crate::ui::MessagesApp;

pub fn render_composer(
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
