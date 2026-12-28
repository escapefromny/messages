//! New Message pane (`To:` field with live contact autocomplete + `+` contact picker).

use gpui::{
    AnyElement, Context, Corners, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ObjectFit, ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled,
    StyledImage, div, img, prelude::FluentBuilder, px,
};
use gpui_component::input::Input;

use crate::api::Contact;
use crate::title_bar;
use crate::ui::format::{avatar_fg, initials, parse_hex_color};
use crate::ui::{MediaState, MessagesApp};

pub fn filter_contacts<'a>(contacts: &'a [Contact], query: &str) -> Vec<&'a Contact> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return contacts.iter().take(100).collect();
    }
    let q_digits = only_digits(&q);
    contacts
        .iter()
        .filter(|c| {
            c.name.to_ascii_lowercase().contains(&q)
                || c.formatted_phone.to_ascii_lowercase().contains(&q)
                || c.phone.to_ascii_lowercase().contains(&q)
                || (!q_digits.is_empty() && only_digits(&c.phone).contains(&q_digits))
        })
        .take(50)
        .collect()
}

pub fn only_digits(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

pub fn render_new_message_pane(
    app: &MessagesApp,
    corners: Corners<Pixels>,
    cx: &mut Context<MessagesApp>,
) -> impl IntoElement {
    let p = &app.appearance.palette;
    let query = app.to_input.read(cx).value().to_string();
    let trimmed = query.trim().to_owned();
    let matches = filter_contacts(&app.contacts, &trimmed);
    let show_autocomplete = !trimmed.is_empty();
    let show_picker = app.show_contact_picker;

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .rounded_tr(corners.top_right)
        .rounded_br(corners.bottom_right)
        .bg(p.view_bg)
        .child(
            div()
                .h(title_bar::HEIGHT)
                .px(px(16.0))
                .flex()
                .items_center()
                .gap(px(8.0))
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
                        .text_size(px(13.5))
                        .text_color(p.muted_fg)
                        .child("To:"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .child(
                            Input::new(&app.to_input)
                                .appearance(false)
                                .bordered(false),
                        ),
                )
                .child(
                    div()
                        .id("contact-picker-toggle")
                        .w(px(30.0))
                        .h(px(30.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(p.card_border)
                        .text_size(px(18.0))
                        .line_height(px(18.0))
                        .text_color(if show_picker {
                            p.accent_bg
                        } else {
                            p.muted_fg
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(p.card_hover).text_color(p.window_fg))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_contact_picker = !this.show_contact_picker;
                            cx.notify();
                        }))
                        .child("+"),
                ),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .when(show_autocomplete, |el| {
                    el.child(render_dropdown(app, &matches, &trimmed, cx))
                })
                .when(!show_autocomplete && show_picker, |el| {
                    el.child(render_picker_popover(app, &app.contacts, cx))
                }),
        )
}

fn render_dropdown(
    app: &MessagesApp,
    matches: &[&Contact],
    raw_query: &str,
    cx: &mut Context<MessagesApp>,
) -> AnyElement {
    let p = &app.appearance.palette;
    let digits = only_digits(raw_query);
    let can_send_raw = matches.is_empty() && digits.len() >= 7;
    let raw_target = raw_query.to_owned();

    div()
        .id("to-autocomplete")
        .absolute()
        .top(px(8.0))
        .left(px(16.0))
        .w(px(360.0))
        .max_h(px(400.0))
        .overflow_y_scroll()
        .p(px(6.0))
        .rounded(px(10.0))
        .bg(p.card_bg)
        .border_1()
        .border_color(p.card_border)
        .flex()
        .flex_col()
        .gap(px(2.0))
        .children(
            matches
                .iter()
                .map(|c| render_contact_row(app, c, "ac", cx)),
        )
        .when(can_send_raw, |el| {
            el.child(
                div()
                    .id("to-raw-number")
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(p.card_hover))
                    .text_size(px(13.0))
                    .text_color(p.accent_bg)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.start_conversation_with_phone(raw_target.clone(), cx);
                    }))
                    .child(format!("Message {raw_query}")),
            )
        })
        .when(matches.is_empty() && !can_send_raw, |el| {
            el.child(
                div()
                    .px(px(10.0))
                    .py(px(8.0))
                    .text_size(px(12.5))
                    .text_color(p.muted_fg)
                    .child("No matching contacts."),
            )
        })
        .into_any_element()
}

fn render_picker_popover(
    app: &MessagesApp,
    contacts: &[Contact],
    cx: &mut Context<MessagesApp>,
) -> AnyElement {
    let p = &app.appearance.palette;
    div()
        .id("contact-picker-popover")
        .absolute()
        .top(px(8.0))
        .right(px(16.0))
        .w(px(320.0))
        .max_h(px(460.0))
        .overflow_y_scroll()
        .p(px(6.0))
        .rounded(px(10.0))
        .bg(p.card_bg)
        .border_1()
        .border_color(p.card_border)
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .px(px(10.0))
                .py(px(4.0))
                .text_size(px(11.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(p.muted_fg)
                .child("All Contacts"),
        )
        .children(
            contacts
                .iter()
                .take(150)
                .map(|c| render_contact_row(app, c, "pk", cx)),
        )
        .when(contacts.is_empty(), |el| {
            el.child(
                div()
                    .px(px(10.0))
                    .py(px(8.0))
                    .text_size(px(12.5))
                    .text_color(p.muted_fg)
                    .child("No contacts loaded."),
            )
        })
        .into_any_element()
}

pub fn render_contact_row(
    app: &MessagesApp,
    contact: &Contact,
    prefix: &str,
    cx: &mut Context<MessagesApp>,
) -> AnyElement {
    let p = &app.appearance.palette;
    let display = if !contact.name.is_empty() {
        contact.name.clone()
    } else if !contact.formatted_phone.is_empty() {
        contact.formatted_phone.clone()
    } else {
        contact.phone.clone()
    };
    let sub = if !contact.formatted_phone.is_empty() {
        contact.formatted_phone.clone()
    } else {
        contact.phone.clone()
    };
    let phone = contact.phone.clone();
    let avatar_bg = parse_hex_color(&contact.avatar_hex, p.accent_bg);
    let avatar_img = (!contact.avatar_url.is_empty())
        .then(|| match app.media.get(&contact.avatar_url) {
            Some(MediaState::Ready(image)) => Some(image.clone()),
            _ => None,
        })
        .flatten();
    let row_id = SharedString::from(format!("{prefix}-contact-{}", contact.id));
    let av_id = SharedString::from(format!("{prefix}-av-{}", contact.id));

    div()
        .id(row_id)
        .w_full()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .cursor_pointer()
        .hover(|s| s.bg(p.card_hover))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.start_conversation_with_phone(phone.clone(), cx);
        }))
        .child(if let Some(image) = avatar_img {
            img(image)
                .id(av_id)
                .w(px(30.0))
                .h(px(30.0))
                .rounded_full()
                .flex_shrink_0()
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            div()
                .w(px(30.0))
                .h(px(30.0))
                .rounded_full()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(avatar_bg)
                .text_color(avatar_fg(avatar_bg))
                .text_size(px(11.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(initials(&display))
                .into_any_element()
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(p.view_fg)
                        .child(display),
                )
                .when(!sub.is_empty(), |el| {
                    el.child(
                        div()
                            .truncate()
                            .text_size(px(11.5))
                            .text_color(p.accent_bg)
                            .child(sub),
                    )
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{filter_contacts, only_digits};
    use crate::api::Contact;

    #[test]
    fn filters_by_name_and_digits() {
        let contacts = vec![
            Contact {
                id: "1".into(),
                participant_id: String::new(),
                name: "Sam (Samuel) Gordon".into(),
                phone: "+15035550166".into(),
                formatted_phone: "(503) 555-0166".into(),
                avatar_hex: String::new(),
                avatar_url: String::new(),
            },
            Contact {
                id: "2".into(),
                participant_id: String::new(),
                name: "Irene Cole".into(),
                phone: "+19715550191".into(),
                formatted_phone: "(971) 555-0191".into(),
                avatar_hex: String::new(),
                avatar_url: String::new(),
            },
        ];
        assert_eq!(filter_contacts(&contacts, "samuel").len(), 1);
        assert_eq!(filter_contacts(&contacts, "5550191")[0].id, "2");
        assert_eq!(only_digits("+1 (503) 555-0166"), "15035550166");
    }
}
