//! Message history in the open thread: merging the newest page, and loading older ones on scroll.

use std::time::{Duration, Instant};

use gpui::{Context, px};

use crate::api::Message;
use crate::backend::OlderMessages;
use crate::ui::MessagesApp;
use crate::ui::event_decode::{matches_incoming_message, upsert_message_in_list};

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

/// Replaces the newest page of `current`, keeping the older messages below it (newest first).
///
/// They are kept only when the pages meet. Otherwise messages are missing in between, and
/// keeping them would show the gap as if nothing were there.
pub(crate) fn merge_newest_page(current: &[Message], mut newest: Vec<Message>) -> Vec<Message> {
    if newest.len() >= PAGE_SIZE
        && let Some(oldest) = newest.last()
        && let Some(meets_at) = current.iter().position(|m| m.id == oldest.id)
    {
        newest.extend_from_slice(&current[meets_at + 1..]);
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
    /// Drops the shown rows that a page from the phone does not vouch for, before it is applied.
    ///
    /// Meeting any shown row is not enough: a message pushed live can have gaps on both sides.
    /// The page has to reach down to where the last synced page started.
    pub(crate) fn drop_unconfirmed(&mut self, id: &str, synced: &[Message]) {
        let previous = match synced.first() {
            Some(newest) => self
                .synced_from
                .insert(id.to_owned(), newest.id.clone()),
            None => self.synced_from.remove(id),
        };
        let Some(list) = self.messages.get_mut(id) else {
            return;
        };
        let position = |wanted: &str| list.iter().position(|m| m.id == wanted);
        let from = previous.and_then(|id| position(&id));
        let reaches = synced.last().and_then(|oldest| position(&oldest.id));
        if let Some(reaches) = reaches
            && from.is_none_or(|from| reaches < from)
        {
            list.truncate(reaches + 1);
        }
    }

    /// Shows the newest page of a thread, following it when the view is at the bottom.
    pub(crate) fn apply_newest_page(
        &mut self,
        id: String,
        newest: Vec<Message>,
        scroll_on_load: bool,
        cx: &mut Context<Self>,
    ) {
        let visible = self.selected_id.as_deref() == Some(id.as_str()) && !self.composing_new;
        if visible {
            self.mark_shown_read(&id, &newest);
        }
        self.ensure_media_for_messages(&newest, cx);
        self.ensure_link_previews_for_messages(&newest, cx);

        let current = self.messages.get(&id);
        let was_uncached = current.is_none();
        let current = current.map_or(&[][..], Vec::as_slice);
        // Once the phone can be asked again, pages read offline are loaded again without gaps.
        let reload = self.health.state == "connected" && self.paged_offline.remove(&id);
        let merged = if reload {
            newest
        } else {
            merge_newest_page(current, newest)
        };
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
        if oldest.is_none_or(|m| m.id != before_id) {
            // The list changed underneath, so this page no longer continues it. By now another
            // request may be running, which keeps its state.
            if self.older_pages.get(&id) == Some(&OlderPage::Loading(before_id.to_owned())) {
                self.older_pages.remove(&id);
            }
            return;
        }
        match res {
            Ok(older) if older.messages.is_empty() => {
                self.older_pages.insert(id, OlderPage::StartReached);
            }
            Ok(older) => {
                self.ensure_media_for_messages(&older.messages, cx);
                self.ensure_link_previews_for_messages(&older.messages, cx);
                self.older_pages.remove(&id);
                if !older.from_phone {
                    self.paged_offline.insert(id.clone());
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
