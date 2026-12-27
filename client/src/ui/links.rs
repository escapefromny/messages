//! Clickable URL detection, inline linkification, and link-preview card rendering.

use std::ops::Range;
use std::process::{Command, Stdio};

use gpui::{
    AnyElement, HighlightStyle, InteractiveElement, InteractiveText, IntoElement, ObjectFit,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledImage, StyledText,
    UnderlineStyle, div, img, prelude::FluentBuilder, px,
};

use crate::api::{LinkPreview, Message};
use crate::ui::{LinkPreviewState, MediaState, MessagesApp};

/// Finds `http://` and `https://` URLs in `text`, trimming common trailing punctuation.
pub fn extract_urls(text: &str) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    let mut search_from = 0;
    while search_from < text.len() {
        let rest = &text[search_from..];
        let next = [rest.find("https://"), rest.find("http://")]
            .into_iter()
            .flatten()
            .min();
        let Some(rel_start) = next else {
            break;
        };
        let start = search_from + rel_start;
        let tail = &text[start..];
        let raw_end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\''))
            .unwrap_or(tail.len());
        let mut url_slice = &tail[..raw_end];
        while let Some(last) = url_slice.chars().last() {
            if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']') {
                url_slice = &url_slice[..url_slice.len() - last.len_utf8()];
            } else {
                break;
            }
        }
        let end = start + url_slice.len();
        if url_slice.len() > "https://".len() {
            out.push((start..end, url_slice.to_owned()));
        }
        search_from = (start + raw_end).max(start + 1);
    }
    out
}

pub fn first_url(text: &str) -> Option<String> {
    extract_urls(text).into_iter().next().map(|(_, u)| u)
}

pub fn open_url_externally(url: &str) {
    let owned = url.to_owned();
    std::thread::spawn(move || {
        let _ = Command::new("xdg-open")
            .arg(&owned)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    });
}

pub fn render_linkified_text(
    msg_id: &str,
    text: &str,
    link_color: gpui::Hsla,
) -> AnyElement {
    let found = extract_urls(text);
    if found.is_empty() {
        return div().child(text.to_owned()).into_any_element();
    }
    let ranges: Vec<Range<usize>> = found.iter().map(|(r, _)| r.clone()).collect();
    let urls: Vec<String> = found.into_iter().map(|(_, u)| u).collect();
    let style = HighlightStyle {
        color: Some(link_color),
        underline: Some(UnderlineStyle {
            thickness: px(1.0),
            color: Some(link_color),
            wavy: false,
        }),
        ..Default::default()
    };
    let highlights = ranges.iter().cloned().map(|r| (r, style));
    let styled = StyledText::new(text.to_owned()).with_highlights(highlights);
    InteractiveText::new(SharedString::from(format!("link-text-{msg_id}")), styled)
        .on_click(ranges, move |idx, _, _| {
            if let Some(url) = urls.get(idx) {
                open_url_externally(url);
            }
        })
        .into_any_element()
}

pub fn render_link_preview_card(
    app: &MessagesApp,
    msg: &Message,
) -> Option<AnyElement> {
    let preview = if let Some(lp) = msg.link_preview.as_ref() {
        lp
    } else {
        let url = first_url(&msg.text)?;
        match app.link_previews.get(&url) {
            Some(LinkPreviewState::Ready(p)) => p,
            _ => return None,
        }
    };
    if preview.title.is_empty() && preview.description.is_empty() && preview.image_url.is_empty() {
        return None;
    }
    Some(build_card(app, &msg.id, preview))
}

fn build_card(app: &MessagesApp, msg_id: &str, preview: &LinkPreview) -> AnyElement {
    let p = &app.appearance.palette;
    let open_url = preview.url.clone();
    let thumb = (!preview.image_url.is_empty())
        .then(|| match app.media.get(&preview.image_url) {
            Some(MediaState::Ready(image)) => Some((preview.image_url.clone(), image.clone())),
            _ => None,
        })
        .flatten();
    let mut card_bg = p.card_bg;
    if p.is_dark() {
        card_bg.l = (card_bg.l + 0.04).min(1.0);
    } else {
        card_bg.l = (card_bg.l - 0.03).max(0.0);
    }

    div()
        .id(SharedString::from(format!("lp-card-{msg_id}")))
        .w_full()
        .max_w(px(360.0))
        .rounded(px(8.0))
        .overflow_hidden()
        .bg(card_bg)
        .border_1()
        .border_color(p.card_border)
        .cursor_pointer()
        .on_click(move |_, _, _| open_url_externally(&open_url))
        .when_some(thumb, |el, (img_url, image)| {
            el.child(
                img(image)
                    .id(SharedString::from(format!("lp-img-{msg_id}-{img_url}")))
                    .w_full()
                    .h(px(150.0))
                    .object_fit(ObjectFit::Cover),
            )
        })
        .child(
            div()
                .px(px(10.0))
                .py(px(8.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .when(!preview.site_name.is_empty(), |el| {
                    el.child(
                        div()
                            .truncate()
                            .text_size(px(10.5))
                            .text_color(p.muted_fg)
                            .child(preview.site_name.clone()),
                    )
                })
                .when(!preview.title.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.view_fg)
                            .child(preview.title.clone()),
                    )
                })
                .when(!preview.description.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.muted_fg)
                            .child(preview.description.clone()),
                    )
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::extract_urls;

    #[test]
    fn extracts_and_trims_urls() {
        let text = "check out https://github.com/escapefromny/terminal, and (http://example.com/a).";
        let got: Vec<String> = extract_urls(text).into_iter().map(|(_, u)| u).collect();
        assert_eq!(
            got,
            vec![
                "https://github.com/escapefromny/terminal",
                "http://example.com/a"
            ]
        );
    }

    #[test]
    fn ignores_plain_text() {
        assert!(extract_urls("no links here").is_empty());
    }
}
