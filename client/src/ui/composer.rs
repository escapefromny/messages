//! Minimal bottom message composer matching Google Messages: left media icons, seamless rounded
//! pill holding attachments and a gpui-component multi-line Textarea, inline send icon.

use gpui::{
    Context, Corners, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::input::{Backspace, Textarea};

use crate::ui::MessagesApp;
use crate::ui::attachment_tray::render_tray;
use crate::ui::icons::{self, Icon};

pub fn render_composer(
    app: &MessagesApp,
    corners: Corners<Pixels>,
    cx: &mut Context<MessagesApp>,
) -> impl IntoElement {
    let p = &app.appearance.palette;
    let can_send = app.can_send(cx);

    let icon_btn = |id: &'static str, icon: Icon| {
        div()
            .id(id)
            .group(icons::BUTTON)
            .w(px(32.0))
            .h(px(32.0))
            .rounded_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(p.card_hover))
            .child(icon.draw_hoverable(20.0, p.muted_fg, p.window_fg))
    };
    let tray = render_tray(app, cx);
    let this = cx.entity();

    div()
        .absolute()
        .bottom_0()
        .left_0()
        .right_0()
        .px(px(16.0))
        .pt(px(12.0))
        .pb(px(14.0))
        .rounded_br(corners.bottom_right)
        .bg(p.window_bg.opacity(0.84))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .when_some(app.draft().replying_to.as_ref(), |el, target| {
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
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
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
                            .group(icons::BUTTON)
                            .p(px(3.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(p.card_hover))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_reply(cx)))
                            .child(Icon::Close.draw_hoverable(14.0, p.muted_fg, p.window_fg)),
                    ),
            )
        })
        .when(app.draft().sending > 0, |el| {
            let count = app.draft().sending;
            let noun = if count == 1 { "attachment" } else { "attachments" };
            el.child(
                div()
                    .px(px(12.0))
                    .text_size(px(12.0))
                    .text_color(p.muted_fg)
                    .child(format!("Sending {count} {noun}...")),
            )
        })
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .pb(px(4.0))
                        .child(icon_btn("btn-emoji", Icon::Emoji))
                        .child(icon_btn("btn-attach", Icon::Attach).on_click(cx.listener(
                            |this, _, window, cx| this.pick_attachments(window, cx),
                        ))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pl(px(12.0))
                        .pr(px(8.0))
                        .py(px(4.0))
                        .when(tray.is_some(), |el| el.pt(px(12.0)))
                        .rounded(px(20.0))
                        .border_1()
                        .border_color(p.input_border)
                        .bg(p.window_bg.opacity(0.92))
                        // The text lets this through when it has nothing left to delete.
                        .on_action(cx.listener(|this, _: &Backspace, _, cx| {
                            if let Some(last) = this.draft().attachments.len().checked_sub(1) {
                                this.remove_attachment(last, cx);
                            }
                        }))
                        .children(tray)
                        .child(
                            div()
                                .flex()
                                .items_end()
                                .gap(px(6.0))
                                .child(
                                    div().flex_1().min_w_0().text_size(px(13.5)).child(
                                        Textarea::new(&app.composer)
                                            .appearance(false)
                                            .bordered(false)
                                            .on_paste(move |clipboard, window, cx| {
                                                this.update(cx, |this, cx| {
                                                    this.paste_attachments(clipboard, window, cx)
                                                })
                                            }),
                                    ),
                                )
                                .child(
                                    div()
                                        .id("send-btn")
                                        .w(px(32.0))
                                        .h(px(32.0))
                                        .rounded_full()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(p.card_hover))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.send_draft(window, cx);
                                        }))
                                        .child(Icon::Send.draw(
                                            20.0,
                                            if can_send { p.accent_bg } else { p.muted_fg },
                                        )),
                                ),
                        ),
                ),
        )
}
