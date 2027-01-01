//! Message history in the open thread: merging the newest page, and loading older ones on scroll.

use std::time::{Duration, Instant};

use gpui::{Context, px};

use crate::api::Message;
use crate::backend::OlderMessages;
use crate::ui::MessagesApp;
use crate::ui::updates::{matches_incoming_message, upsert_message_in_list};

pub(crate) const PAGE_SIZE: usize = 50;

/// How close to the top the view gets before the next older page is loaded.
const LOAD_OLDER_WITHIN: f32 = 600.0;
const RETRY_AFTER: Duration = Duration::from_secs(10);

/// Why the next older page of a thread is not being asked for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum OlderPage {
    /// The page before this message was asked for.
    Loading(String),
    StartReached,
    Failed(Instant),
}

impl OlderPage {
    fn blocks_loading(&self) -> bool {
        match self {
            Self::Loading(_) | Self::StartReached => true,
            Self::Failed(at) => at.elapsed() < RETRY_AFTER,
        }
    }
}

/// Where a message sorts in its thread.
type Position = (i64, String);

fn position(msg: &Message) -> Position {
    (msg.timestamp_ms, msg.id.clone())
}

/// A part of a thread that the phone confirmed to have no gaps.
///
/// Stored messages can have gaps anywhere, because one is stored for every live push, however
/// much was missed around it. Only pages from the phone say what lies next to what.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SyncedRange {
    newest: Position,
    oldest: Position,
}

impl SyncedRange {
    /// Joins the newest page from the phone to the range before it, if they touch.
    fn extend(previous: Option<Self>, page: &[Message]) -> Option<Self> {
        // A send that the phone did not confirm yet will move to the phone's own time.
        let mut confirmed = page.iter().filter(|m| m.id != m.tmp_id);
        let newest = position(confirmed.next()?);
        let oldest = confirmed.next_back().map_or_else(|| newest.clone(), position);
        let oldest = match previous {
            Some(range) if oldest <= range.newest => oldest.min(range.oldest),
            _ => oldest,
        };
        Some(Self { newest, oldest })
    }
}

/// Replaces the newest page of `current`, keeping the older messages below it (newest first).
///
/// Nothing older than `floor` is kept, which is where a synced range ends. Without one, older
/// messages are kept only when the pages meet, and a short page is all there is.
pub(crate) fn merge_newest_page(
    current: &[Message],
    mut newest: Vec<Message>,
    floor: Option<&Position>,
) -> Vec<Message> {
    let full = newest.len() >= PAGE_SIZE;
    if let Some(oldest) = newest.last().map(position)
        && (floor.is_some() || (full && current.iter().any(|m| m.id == oldest.1)))
    {
        newest.extend(current.iter().filter(|m| position(m) < oldest).cloned());
    }
    if let Some(floor) = floor {
        newest.retain(|m| position(m) >= *floor);
    }
    newest
}

/// Whether an updated message can be shown in `list` (newest first) without hiding a gap.
///
/// An update to a message older than the list, such as a reaction, waits until it is paged in.
pub(crate) fn belongs_in_list(list: &[Message], msg: &Message) -> bool {
    list.last()
        .is_none_or(|oldest| msg.timestamp_ms >= oldest.timestamp_ms)
        || list.iter().any(|m| matches_incoming_message(m, msg))
}

impl MessagesApp {
    /// Records that `page` is the newest page of a thread on the phone.
    pub(crate) fn extend_synced_range(&mut self, id: &str, page: &[Message]) {
        let previous = self.synced_ranges.remove(id);
        if let Some(range) = SyncedRange::extend(previous, page) {
            self.synced_ranges.insert(id.to_owned(), range);
        }
    }

    /// Whether a stored page is outdated, given the synced range at the time it was read. It may
    /// lack what another fetch brought since. The next poll reads it again.
    pub(crate) fn is_outdated(&self, id: &str, read_in: Option<&SyncedRange>) -> bool {
        self.synced_ranges.get(id) != read_in
    }

    /// Shows the newest page of a thread, following it when the view is at the bottom.
    pub(crate) fn apply_newest_page(
        &mut self,
        id: String,
        mut newest: Vec<Message>,
        scroll_on_load: bool,
        cx: &mut Context<Self>,
    ) {
        let visible = self.selected_id.as_deref() == Some(id.as_str()) && !self.composing_new;
        if visible {
            self.mark_shown_read(&id, &newest);
        }
        self.keep_pictures(&mut newest);
        self.ensure_media_for_messages(&newest, cx);
        self.ensure_link_previews_for_messages(&newest, cx);

        let current = self.messages.get(&id);
        let was_uncached = current.is_none();
        let current = current.map_or(&[][..], Vec::as_slice);
        // Offline, stored messages beyond the synced range are better than none.
        let floor = self
            .synced_ranges
            .get(&id)
            .filter(|_| self.health.state == "connected")
            .map(|range| &range.oldest);
        let merged = merge_newest_page(current, newest, floor);
        let has_new = current.first().map(|m| &m.id) != merged.first().map(|m| &m.id);
        let oldest_changed = current.last().map(|m| &m.id) != merged.last().map(|m| &m.id);

        if self.selected_id.as_deref() == Some(id.as_str())
            && ((scroll_on_load && was_uncached)
                || ((scroll_on_load || has_new || oldest_changed) && self.is_near_bottom()))
        {
            self.scroll_to_bottom_pending = true;
        }
        if oldest_changed {
            self.older_pages.remove(&id);
        }
        self.messages.insert(id, merged);
    }

    /// Tells the phone that the newest message was seen, once for each message that brings news.
    fn mark_shown_read(&mut self, id: &str, newest: &[Message]) {
        let Some(latest) = newest.first() else {
            return;
        };
        let Some(conv) = self.conversations.iter_mut().find(|c| c.id == id) else {
            return;
        };
        // A sync can bring newer messages after the unread flag was already cleared.
        let read = self.last_read.get(id);
        let is_news = !latest.from_me && read.is_some_and(|read| *read != latest.id);
        if !conv.unread && !is_news {
            return;
        }
        conv.unread = false;
        self.last_read.insert(id.to_owned(), latest.id.clone());
        let (client, conv_id, latest) = (self.client.clone(), id.to_owned(), latest.id.clone());
        std::thread::spawn(move || {
            let _ = client.mark_read(&conv_id, &latest);
        });
    }

    /// Puts back a message whose deletion failed.
    pub(crate) fn restore_message(&mut self, msg: Message) {
        if let Some(list) = self.messages.get_mut(&msg.conversation_id)
            && belongs_in_list(list, &msg)
        {
            upsert_message_in_list(list, msg);
        } else {
            // It was the oldest one shown, so let it be paged in again.
            self.older_pages.remove(&msg.conversation_id);
        }
    }

    /// Loads the page above the oldest shown message once the view gets close to it.
    pub(crate) fn load_older_if_near_top(&mut self, cx: &mut Context<Self>) {
        if self.composing_new || self.scroll_handle.offset().y < px(-LOAD_OLDER_WITHIN) {
            return;
        }
        let Some(id) = self.selected_id.clone() else {
            return;
        };
        if self.older_pages.get(&id).is_some_and(OlderPage::blocks_loading) {
            return;
        }
        let Some(oldest) = self.messages.get(&id).and_then(|m| m.last()).cloned() else {
            return;
        };
        self.older_pages
            .insert(id.clone(), OlderPage::Loading(oldest.id.clone()));

        let client = self.client.clone();
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let res = client.fetch_older_messages(&oldest, PAGE_SIZE);
            let _ = tx.send_blocking((oldest.id, res));
        });
        cx.spawn(async move |this, cx| {
            if let Ok((before_id, res)) = rx.recv().await {
                let _ = this.update(cx, |app, cx| {
                    app.apply_older_page(id, &before_id, res, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn apply_older_page(
        &mut self,
        id: String,
        before_id: &str,
        res: anyhow::Result<OlderMessages>,
        cx: &mut Context<Self>,
    ) {
        let oldest = self.messages.get(&id).and_then(|m| m.last());
        let Some(before) = oldest.filter(|m| m.id == before_id).map(position) else {
            // The list changed underneath, so this page no longer continues it. By now another
            // request may be running, which keeps its state.
            if self.older_pages.get(&id) == Some(&OlderPage::Loading(before_id.to_owned())) {
                self.older_pages.remove(&id);
            }
            return;
        };
        match res {
            Ok(older) if older.messages.is_empty() => {
                // Nothing can be missing further down, even if a message turns up there later.
                if let Some(range) = self.synced_ranges.get_mut(&id)
                    && before >= range.oldest
                {
                    range.oldest = (i64::MIN, String::new());
                }
                self.older_pages.insert(id, OlderPage::StartReached);
            }
            Ok(older) => {
                self.ensure_media_for_messages(&older.messages, cx);
                self.ensure_link_previews_for_messages(&older.messages, cx);
                self.older_pages.remove(&id);
                if older.from_phone
                    && let Some(range) = self.synced_ranges.get_mut(&id)
                    && before >= range.oldest
                    && let Some(last) = older.messages.last()
                {
                    range.oldest = position(last);
                }
                self.messages.entry(id).or_default().extend(older.messages);
            }
            Err(_) => {
                self.older_pages
                    .insert(id, OlderPage::Failed(Instant::now()));
            }
        }
    }
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "history_model_tests.rs"]
mod model_tests;
