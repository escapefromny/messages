//! The interface's icons, from Hugeicons. `assets/icons/import.py` adds more.

use gpui::{Hsla, InteractiveElement, Styled, Svg, px, svg};

/// Name for the `group` of a button whose icon changes color on hover.
pub const BUTTON: &str = "icon-button";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Add,
    Attach,
    Close,
    Compose,
    Emoji,
    Gif,
    Search,
    Send,
    Sticker,
}

impl Icon {
    fn art(self) -> &'static [u8] {
        match self {
            Self::Add => include_bytes!("../../assets/icons/add-01.svg"),
            Self::Attach => include_bytes!("../../assets/icons/attachment-01.svg"),
            Self::Close => include_bytes!("../../assets/icons/cancel-01.svg"),
            Self::Compose => include_bytes!("../../assets/icons/pencil-edit-02.svg"),
            Self::Emoji => include_bytes!("../../assets/icons/smile.svg"),
            Self::Gif => include_bytes!("../../assets/icons/gif-01.svg"),
            Self::Search => include_bytes!("../../assets/icons/search-01.svg"),
            Self::Send => include_bytes!("../../assets/icons/sent-02.svg"),
            Self::Sticker => include_bytes!("../../assets/icons/sticker.svg"),
        }
    }

    pub fn draw(self, size: f32, color: Hsla) -> Svg {
        svg()
            .data(self.art())
            .size(px(size))
            .flex_shrink_0()
            .text_color(color)
    }

    /// An icon that turns `hover` while the pointer is over its [`BUTTON`]
    /// group. An svg does not take on the text color of the element it is in.
    pub fn draw_hoverable(self, size: f32, color: Hsla, hover: Hsla) -> Svg {
        self.draw(size, color)
            .group_hover(BUTTON, move |s| s.text_color(hover))
    }
}

#[cfg(test)]
#[path = "icons_tests.rs"]
mod tests;
