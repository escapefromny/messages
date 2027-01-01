//! Applies what `grcs` reports to what is shown.

use std::time::Instant;

use gpui::Context;

use crate::api::{BackendEvent, Conversation, Health, Message};
use crate::ui::MessagesApp;
use crate::ui::history::belongs_in_list;
use crate::ui::updates::upsert_message_in_list;

impl MessagesApp {
    pub(crate) fn handle_backend_event(&mut self, event: BackendEvent, cx: &mut Context<Self>) {
        match event {
            BackendEvent::Status(status) => apply_status(&mut self.health, status),
            BackendEvent::Conversations(changed) => self.update_conversations(changed, cx),
            BackendEvent::ConversationDeleted(id) => self.forget_conversation(&id),
            BackendEvent::Messages(changed) => self.update_messages(changed, cx),
            BackendEvent::MessageDeleted(id) => {
                for list in self.messages.values_mut() {
                    list.retain(|m| m.id != id);
                }
                if self.selected_message_id.as_ref() == Some(&id) {
                    self.selected_message_id = None;
                }
            }
            BackendEvent::Typing {
                conversation_id,
                participant_id,
                typing,
            } => self.update_typing(&conversation_id, participant_id, typing),
            BackendEvent::ContactsUpdated => self.spawn_fetch_contacts(false, cx),
        }
        cx.notify();
    }

    fn update_conversations(&mut self, changed: Vec<Conversation>, cx: &mut Context<Self>) {
        for conv in changed {
            for pt in &conv.participants {
                if !pt.is_me && !pt.avatar_url.is_empty() {
                    self.ensure_media_url(pt.avatar_url.clone(), "image/jpeg".to_owned(), cx);
                }
            }
            if let Some(existing) = self.conversations.iter_mut().find(|c| c.id == conv.id) {
                *existing = conv;
            } else {
                self.conversations.insert(0, conv);
            }
        }
        self.conversations
            .sort_by_key(|c| std::cmp::Reverse(c.last_message_at_ms));
    }

    fn forget_conversation(&mut self, id: &str) {
        self.conversations.retain(|c| c.id != id);
        self.messages.remove(id);
        self.older_pages.remove(id);
        self.synced_ranges.remove(id);
        self.last_read.remove(id);
        self.forget_draft(id);
        self.typing.forget_thread(id);
        if self.selected_id.as_deref() == Some(id) {
            self.selected_id = self.conversations.first().map(|c| c.id.clone());
        }
    }

    fn update_typing(&mut self, conv_id: &str, who: String, typing: bool) {
        let is_active = self.selected_id.as_deref() == Some(conv_id);
        if typing && is_active && self.is_near_bottom() {
            self.scroll_to_bottom_pending = true;
        }
        self.typing.set(conv_id, who, typing, Instant::now());
    }

    fn update_messages(&mut self, mut changed: Vec<Message>, cx: &mut Context<Self>) {
        self.keep_pictures(&mut changed);
        self.ensure_media_for_messages(&changed, cx);
        self.ensure_link_previews_for_messages(&changed, cx);
        for msg in changed {
            if !msg.tmp_id.is_empty()
                && msg.id != msg.tmp_id
                && self.selected_message_id.as_ref() == Some(&msg.tmp_id)
            {
                self.selected_message_id = Some(msg.id.clone());
            }
            let conv_id = msg.conversation_id.clone();
            let sender = (!msg.from_me).then(|| msg.sender_id.clone());
            let is_active = self.selected_id.as_ref() == Some(&conv_id);
            let near_bottom = self.is_near_bottom();
            let list = self.messages.entry(conv_id.clone()).or_default();
            if !belongs_in_list(list, &msg) {
                continue;
            }
            if upsert_message_in_list(list, msg) {
                if let Some(sender) = sender {
                    self.typing.message_arrived(&conv_id, &sender);
                }
                if is_active && near_bottom {
                    self.scroll_to_bottom_pending = true;
                }
            }
        }
    }
}

/// A status without an account keeps the known one, unless the phone was unpaired.
fn apply_status(health: &mut Health, mut status: Health) {
    if status.state == "unpaired" {
        status.account.clear();
    } else if status.account.is_empty() {
        status.account = std::mem::take(&mut health.account);
    }
    *health = status;
}

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;
