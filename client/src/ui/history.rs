//! Message history in the open thread: merging the newest page, and loading older ones on scroll.

use std::time::{Duration, Instant};

use gpui::{Context, px};

use crate::api::Message;
use crate::ui::MessagesApp;

pub(crate) const PAGE_SIZE: usize = 50;

/// How close to the top the view gets before the next older page is loaded.
const LOAD_OLDER_WITHIN: f32 = 600.0;
const RETRY_AFTER: Duration = Duration::from_secs(10);

/// Why the next older page of a thread is not being asked for.
#[derive(Debug, Clone, Copy)]
pub(crate) enum OlderPage {
    Loading,
    StartReached,
    Failed(Instant),
}

impl OlderPage {
    fn blocks_loading(self) -> bool {
        match self {
            Self::Loading | Self::StartReached => true,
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

impl MessagesApp {
    /// Shows the newest page of a thread, following it when the view is at the bottom.
    pub(crate) fn apply_newest_page(
        &mut self,
        id: String,
        newest: Vec<Message>,
        scroll_on_load: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(latest) = newest.first()
            && let Some(conv) = self.conversations.iter_mut().find(|c| c.id == id)
            && conv.unread
        {
            conv.unread = false;
            let (client, conv_id, latest) = (self.client.clone(), id.clone(), latest.id.clone());
            std::thread::spawn(move || {
                let _ = client.mark_read(&conv_id, &latest);
            });
        }
        self.ensure_media_for_messages(&newest, cx);
        self.ensure_link_previews_for_messages(&newest, cx);

        let current = self.messages.get(&id);
        let was_uncached = current.is_none();
        let current = current.map_or(&[][..], Vec::as_slice);
        let merged = merge_newest_page(current, newest);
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

    /// Loads the page above the oldest shown message once the view gets close to it.
    pub(crate) fn load_older_if_near_top(&mut self, cx: &mut Context<Self>) {
        if self.composing_new || self.scroll_handle.offset().y < px(-LOAD_OLDER_WITHIN) {
            return;
        }
        let Some(id) = self.selected_id.clone() else {
            return;
        };
        if self.older_pages.get(&id).is_some_and(|p| p.blocks_loading()) {
            return;
        }
        let Some(oldest) = self.messages.get(&id).and_then(|m| m.last()).cloned() else {
            return;
        };
        self.older_pages.insert(id.clone(), OlderPage::Loading);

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
        res: anyhow::Result<Vec<Message>>,
        cx: &mut Context<Self>,
    ) {
        let oldest = self.messages.get(&id).and_then(|m| m.last());
        if oldest.is_none_or(|m| m.id != before_id) {
            // The list changed underneath, so this page no longer continues it.
            self.older_pages.remove(&id);
            return;
        }
        match res {
            Ok(older) if older.is_empty() => {
                // Offline, an empty page only means that nothing older is stored here.
                let next = if self.health.state == "connected" {
                    OlderPage::StartReached
                } else {
                    OlderPage::Failed(Instant::now())
                };
                self.older_pages.insert(id, next);
            }
            Ok(older) => {
                self.ensure_media_for_messages(&older, cx);
                self.ensure_link_previews_for_messages(&older, cx);
                self.older_pages.remove(&id);
                if self.selected_id.as_deref() == Some(id.as_str()) {
                    self.scroll_anchor.hold();
                }
                self.messages.entry(id).or_default().extend(older);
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
