//! The attachments shown above the text in the composer, and the sign that a drop will add some.

use gpui::{
    AnyElement, Context, ExternalPaths, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, div, img, px,
};
use gpui_component::skeleton::Skeleton;

use crate::ui::MessagesApp;
use crate::ui::attachment_file::DraftAttachment;
use crate::ui::icons::{self, Icon};

const TILE: f32 = 72.0;
const GAP: f32 = 8.0;

/// The height the tray adds to the composer.
pub(crate) fn height(app: &MessagesApp) -> f32 {
    if has_tiles(app) { TILE + GAP } else { 0.0 }
}

fn has_tiles(app: &MessagesApp) -> bool {
    !app.draft().attachments.is_empty() || app.draft().loading > 0
}

pub(crate) fn render_tray(app: &MessagesApp, cx: &mut Context<MessagesApp>) -> Option<AnyElement> {
    if !has_tiles(app) {
        return None;
    }
    let tiles: Vec<_> = app
        .draft()
        .attachments
        .iter()
        .enumerate()
        .map(|(index, attachment)| render_tile(app, index, attachment, cx))
        .collect();
    let loading = (0..app.draft().loading)
        .map(|_| Skeleton::new().size(px(TILE)).rounded(px(10.0)).flex_shrink_0());
    Some(
        div()
            .id("attachment-tray")
            .w_full()
            .mb(px(GAP))
            .flex()
            .gap(px(GAP))
            .overflow_x_scroll()
            .children(tiles)
            .children(loading)
            .into_any_element(),
    )
}

fn render_tile(
    app: &MessagesApp,
    index: usize,
    attachment: &DraftAttachment,
    cx: &mut Context<MessagesApp>,
) -> AnyElement {
    let p = &app.appearance.palette;
    let content = match &attachment.thumbnail {
        Some(thumbnail) => img(thumbnail.clone())
            .size(px(TILE))
            .rounded(px(10.0))
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .w(px(190.0))
            .h(px(TILE))
            .pl(px(10.0))
            .pr(px(28.0))
            .rounded(px(10.0))
            .bg(p.card_bg)
            .border_1()
            .border_color(p.card_border)
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(Icon::File.draw(24.0, p.muted_fg))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.5))
                            .child(attachment.file_name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(p.muted_fg)
                            .child(format_size(attachment.data.len())),
                    ),
            )
            .into_any_element(),
    };
    div()
        .relative()
        .flex_shrink_0()
        .child(content)
        .child(
            div()
                .id(SharedString::from(format!("remove-attachment-{index}")))
                .debug_selector(move || format!("remove-attachment-{index}"))
                .group(icons::BUTTON)
                .absolute()
                .top(px(4.0))
                .right(px(4.0))
                .size(px(20.0))
                .rounded_full()
                .bg(p.window_bg)
                .border_1()
                .border_color(p.card_border)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(p.card_hover))
                .on_click(cx.listener(move |this, _, _, cx| this.remove_attachment(index, cx)))
                .child(Icon::Close.draw_hoverable(12.0, p.muted_fg, p.window_fg)),
        )
        .into_any_element()
}

/// Covers the element it is in while files are dragged over it.
pub(crate) fn render_drop_hint(app: &MessagesApp) -> impl IntoElement {
    let p = &app.appearance.palette;
    div()
        .absolute()
        .inset_0()
        .invisible()
        .drag_over::<ExternalPaths>(|s, _, _, _| s.visible())
        .p(px(12.0))
        .child(
            div()
                .size_full()
                .rounded(px(12.0))
                .border_2()
                .border_dashed()
                .border_color(p.accent_bg)
                .bg(p.window_bg.opacity(0.84))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(15.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(p.accent_text)
                .child("Drop to attach"),
        )
}

fn format_size(bytes: usize) -> String {
    const MB: usize = 1024 * 1024;
    if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}
