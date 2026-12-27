//! Single-line text buffer editing logic (char-boundary safe, UTF-16 helpers for IME).

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditText {
    text: String,
    anchor: usize,
    cursor: usize,
}

impl EditText {
    #[cfg(test)]
    pub fn new(text: String) -> Self {
        let cursor = text.len();
        Self {
            text,
            anchor: cursor,
            cursor,
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn is_reversed(&self) -> bool {
        self.cursor < self.anchor
    }

    pub fn selected(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selected()]
    }

    pub fn select(&mut self, range: Range<usize>) {
        self.anchor = self.whole(range.start);
        self.cursor = self.whole(range.end);
    }

    pub fn select_all(&mut self) {
        self.select(0..self.text.len());
    }

    pub fn move_to(&mut self, position: usize, extend: bool) {
        self.cursor = self.whole(position);
        if !extend {
            self.anchor = self.cursor;
        }
    }

    pub fn go(&mut self, motion: Motion, extend: bool) {
        let selected = self.selected();
        let position = match motion {
            Motion::Left if !extend && !selected.is_empty() => selected.start,
            Motion::Right if !extend && !selected.is_empty() => selected.end,
            _ => self.reach(motion),
        };
        self.move_to(position, extend);
    }

    pub fn delete(&mut self, motion: Motion) {
        if self.selected().is_empty() {
            self.cursor = self.reach(motion);
        }
        self.insert("");
    }

    pub fn insert(&mut self, new: &str) {
        self.replace(self.selected(), new);
    }

    pub fn replace(&mut self, range: Range<usize>, new: &str) {
        let new = new.replace("\r\n", "\n").replace('\r', "\n");
        let start = self.whole(range.start);
        let end = self.whole(range.end).max(start);
        self.text.replace_range(start..end, &new);
        self.move_to(start + new.len(), false);
    }

    fn reach(&self, motion: Motion) -> usize {
        let (before, after) = self.text.split_at(self.cursor);
        match motion {
            Motion::Left => before.char_indices().next_back().map_or(0, |(idx, _)| idx),
            Motion::Right => after
                .chars()
                .next()
                .map_or(self.cursor, |ch| self.cursor + ch.len_utf8()),
            Motion::WordLeft => {
                let mut iter = before.char_indices().rev().peekable();
                while iter.peek().is_some_and(|(_, ch)| !ch.is_alphanumeric()) {
                    iter.next();
                }
                let mut pos = 0;
                for (idx, ch) in iter {
                    if !ch.is_alphanumeric() {
                        break;
                    }
                    pos = idx;
                }
                pos
            }
            Motion::WordRight => {
                let mut iter = after.char_indices().peekable();
                while iter.peek().is_some_and(|(_, ch)| !ch.is_alphanumeric()) {
                    iter.next();
                }
                while iter.peek().is_some_and(|(_, ch)| ch.is_alphanumeric()) {
                    iter.next();
                }
                iter.peek()
                    .map_or(self.text.len(), |(idx, _)| self.cursor + *idx)
            }
            Motion::Start => 0,
            Motion::End => self.text.len(),
        }
    }

    fn whole(&self, position: usize) -> usize {
        self.text.floor_char_boundary(position.min(self.text.len()))
    }

    pub fn to_utf16(&self, range: Range<usize>) -> Range<usize> {
        let count = |end: usize| self.text[..self.whole(end)].encode_utf16().count();
        count(range.start)..count(range.end)
    }

    pub fn bytes_at(&self, range: Range<usize>) -> Range<usize> {
        let find = |wanted: usize| {
            let mut count = 0;
            for (index, ch) in self.text.char_indices() {
                if count >= wanted {
                    return index;
                }
                count += ch.len_utf16();
            }
            self.text.len()
        };
        find(range.start)..find(range.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_replace_and_select_all() {
        let mut edit = EditText::new("hello".into());
        edit.insert(" world");
        assert_eq!(edit.as_str(), "hello world");
        edit.select_all();
        edit.insert("hello\r\nworld");
        assert_eq!(edit.as_str(), "hello\nworld");
    }

    #[test]
    fn motion_and_deletion() {
        let mut edit = EditText::new("one two three".into());
        edit.go(Motion::WordLeft, false);
        assert_eq!(edit.cursor(), 8);
        edit.delete(Motion::WordLeft);
        assert_eq!(edit.as_str(), "one three");
        edit.go(Motion::Start, false);
        assert_eq!(edit.cursor(), 0);
        edit.go(Motion::WordRight, false);
        assert_eq!(edit.cursor(), 3);
    }

    #[test]
    fn utf16_round_trip() {
        let edit = EditText::new("é✓x".into());
        assert_eq!(edit.to_utf16(2..5), 1..2);
        assert_eq!(edit.bytes_at(1..2), 2..5);
    }
}
