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

pub(crate) fn resolve_card_preview(
    msg: &Message,
    fetched: Option<&LinkPreviewState>,
) -> Option<LinkPreview> {
    let ready = match fetched {
        Some(LinkPreviewState::Ready(p)) => Some(p),
        _ => None,
    };
    let preview = match (msg.link_preview.as_ref(), ready) {
        (Some(native), _) if !native.image_url.is_empty() => native.clone(),
        (Some(native), Some(og)) => LinkPreview {
            url: if !og.url.is_empty() { og.url.clone() } else { native.url.clone() },
            title: if !og.title.is_empty() { og.title.clone() } else { native.title.clone() },
            description: if !og.description.is_empty() {
                og.description.clone()
            } else {
                native.description.clone()
            },
            site_name: if !og.site_name.is_empty() {
                og.site_name.clone()
            } else {
                native.site_name.clone()
            },
            image_url: og.image_url.clone(),
        },
        (Some(native), None) => native.clone(),
        (None, Some(og)) => og.clone(),
        (None, None) => return None,
    };
    if preview.title.is_empty() && preview.description.is_empty() && preview.image_url.is_empty() {
        return None;
    }
    Some(preview)
}

pub fn render_link_preview_card(
    app: &MessagesApp,
    msg: &Message,
) -> Option<AnyElement> {
    let lookup_url = msg
        .link_preview
        .as_ref()
        .map(|lp| lp.url.trim())
        .filter(|u| !u.is_empty())
        .map(str::to_owned)
        .or_else(|| first_url(&msg.text));
    let fetched = lookup_url.as_deref().and_then(|u| app.link_previews.get(u));
    let preview = resolve_card_preview(msg, fetched)?;
    Some(build_card(app, &msg.id, &preview))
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
                            .text_color(p.window_fg)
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

    #[test]
    fn card_preview_merges_fetched_og_image_with_native_text_fallback() {
        use super::resolve_card_preview;
        use crate::api::{LinkPreview, Message};
        use crate::ui::LinkPreviewState;

        let msg = Message {
            id: "m1".into(),
            tmp_id: String::new(),
            text: "see https://example.com/a".into(),
            link_preview: Some(LinkPreview {
                url: "https://example.com/a".into(),
                title: "Native Title".into(),
                description: "Native Desc".into(),
                site_name: "example.com".into(),
                image_url: String::new(),
            }),
            conversation_id: String::new(),
            sender_id: String::new(),
            sender_name: String::new(),
            from_me: false,
            is_system: false,
            timestamp_ms: 0,
            status: String::new(),
            is_rcs: true,
            reply_to_id: String::new(),
            reactions: Vec::new(),
            attachments: Vec::new(),
        };

        let loading = resolve_card_preview(&msg, Some(&LinkPreviewState::Loading)).unwrap();
        assert_eq!(loading.title, "Native Title");
        assert_eq!(loading.image_url, "");

        let ready_state = LinkPreviewState::Ready(LinkPreview {
            url: "https://example.com/a".into(),
            title: String::new(),
            description: "OG Desc".into(),
            site_name: String::new(),
            image_url: "/v1/media/lp-999".into(),
        });
        let merged = resolve_card_preview(&msg, Some(&ready_state)).unwrap();
        assert_eq!(merged.title, "Native Title");
        assert_eq!(merged.description, "OG Desc");
        assert_eq!(merged.site_name, "example.com");
        assert_eq!(merged.image_url, "/v1/media/lp-999");
    }
}
