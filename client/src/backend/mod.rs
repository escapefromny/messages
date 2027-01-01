//! Unified backend client supporting embedded `grcs` by default and optional remote HTTP/SSE.

mod embedded;
mod events;
#[cfg(test)]
pub(crate) mod history_tests;
pub(crate) mod mapper;
#[cfg(test)]
mod mock_relay_test;
#[cfg(test)]
mod tests;

pub use embedded::EmbeddedBackend;

use crate::api::{
    Contact, Conversation, DaemonEvent, Health, LinkPreview, Message, SendMessageResult,
};
use crate::config::Config;
use crate::http::{HttpClient, spawn_sse_stream};

/// A page of older messages, newest first.
#[derive(Debug)]
pub struct OlderMessages {
    pub messages: Vec<Message>,
    /// Whether the phone returned them. Local messages may have gaps between them.
    pub from_phone: bool,
}

#[derive(Debug, Clone)]
pub enum BackendClient {
    Embedded(EmbeddedBackend),
    Remote(HttpClient),
}

impl BackendClient {
    pub fn from_config(cfg: &Config) -> anyhow::Result<Self> {
        if let Some(url) = cfg.daemon_url.as_deref().filter(|s| !s.trim().is_empty()) {
            return Ok(Self::Remote(HttpClient::new(url)));
        }
        let data_dir = cfg.effective_data_dir()?;
        Ok(Self::Embedded(EmbeddedBackend::open(data_dir)?))
    }

    #[cfg(test)]
    pub fn embedded(client: grcs::Client) -> Self {
        Self::Embedded(EmbeddedBackend::new(client))
    }

    #[cfg(test)]
    pub const fn is_embedded(&self) -> bool {
        matches!(self, Self::Embedded(_))
    }

    pub fn initial_event_seq(&self) -> u64 {
        match self {
            Self::Embedded(e) => e.latest_seq(),
            Self::Remote(_) => 0,
        }
    }

    pub fn health(&self) -> anyhow::Result<Health> {
        match self {
            Self::Embedded(e) => e.health(),
            Self::Remote(r) => r.health(),
        }
    }

    pub fn takeover_session(&self) -> anyhow::Result<Health> {
        match self {
            Self::Embedded(e) => e.takeover_session(),
            Self::Remote(r) => r.takeover_session(),
        }
    }

    pub fn list_conversations(&self, count: usize) -> anyhow::Result<Vec<Conversation>> {
        match self {
            Self::Embedded(e) => e.list_conversations(count),
            Self::Remote(r) => r.list_conversations(count),
        }
    }

    pub fn fetch_messages(&self, conv_id: &str, count: usize) -> anyhow::Result<Vec<Message>> {
        match self {
            Self::Embedded(e) => e.fetch_messages(conv_id, count),
            Self::Remote(r) => r.fetch_messages(conv_id, count),
        }
    }

    /// Fetches the newest messages from the phone if this thread needs it (see
    /// [`grcs::Client::sync_messages`]). A remote daemon does its own syncing.
    pub fn sync_messages(
        &self,
        conv_id: &str,
        count: usize,
    ) -> anyhow::Result<Option<Vec<Message>>> {
        match self {
            Self::Embedded(e) => e.sync_messages(conv_id, count),
            Self::Remote(_) => Ok(None),
        }
    }

    /// Returns the messages before `oldest`, or none at the start of the thread. A remote daemon
    /// has no paging, so there it always looks like the start.
    pub fn fetch_older_messages(
        &self,
        oldest: &Message,
        count: usize,
    ) -> anyhow::Result<OlderMessages> {
        match self {
            Self::Embedded(e) => e.fetch_older_messages(oldest, count),
            Self::Remote(_) => Ok(OlderMessages {
                messages: Vec::new(),
                from_phone: true,
            }),
        }
    }

    pub fn send_message(
        &self,
        conv_id: &str,
        text: &str,
        reply_to_id: Option<&str>,
    ) -> anyhow::Result<SendMessageResult> {
        match self {
            Self::Embedded(e) => e.send_message(conv_id, text, reply_to_id),
            Self::Remote(r) => r.send_message(conv_id, text, reply_to_id),
        }
    }

    /// Encrypts, uploads and sends a file. A remote daemon has no route for this.
    pub fn send_attachment(
        &self,
        conv_id: &str,
        input: grcs::AttachmentInput,
    ) -> anyhow::Result<()> {
        match self {
            Self::Embedded(e) => e.send_attachment(conv_id, input),
            Self::Remote(_) => anyhow::bail!("the remote daemon can't send attachments"),
        }
    }

    pub fn delete_message(&self, message_id: &str) -> anyhow::Result<()> {
        match self {
            Self::Embedded(e) => e.delete_message(message_id),
            Self::Remote(r) => r.delete_message(message_id),
        }
    }

    pub fn mark_read(&self, conv_id: &str, message_id: &str) -> anyhow::Result<()> {
        match self {
            Self::Embedded(e) => e.mark_read(conv_id, message_id),
            Self::Remote(r) => r.mark_read(conv_id, message_id),
        }
    }

    pub fn send_reaction(&self, message_id: &str, emoji: &str, remove: bool) -> anyhow::Result<()> {
        match self {
            Self::Embedded(e) => e.send_reaction(message_id, emoji, remove),
            Self::Remote(r) => r.send_reaction(message_id, emoji, remove),
        }
    }

    pub fn fetch_media(&self, relative_url: &str) -> anyhow::Result<(String, Vec<u8>)> {
        match self {
            Self::Embedded(e) => e.fetch_media(relative_url),
            Self::Remote(r) => r.fetch_media(relative_url),
        }
    }

    pub fn list_contacts(&self, query: &str, refresh: bool) -> anyhow::Result<Vec<Contact>> {
        match self {
            Self::Embedded(e) => e.list_contacts(query, refresh),
            Self::Remote(r) => r.list_contacts(query, refresh),
        }
    }

    pub fn create_conversation(
        &self,
        phone_numbers: &[String],
        group_name: Option<&str>,
    ) -> anyhow::Result<Conversation> {
        match self {
            Self::Embedded(e) => e.create_conversation(phone_numbers, group_name),
            Self::Remote(r) => r.create_conversation(phone_numbers, group_name),
        }
    }

    pub fn fetch_link_preview(&self, target_url: &str) -> anyhow::Result<LinkPreview> {
        match self {
            Self::Embedded(e) => e.fetch_link_preview(target_url),
            Self::Remote(r) => r.fetch_link_preview(target_url),
        }
    }

    pub fn spawn_event_stream(&self, initial_since: u64) -> async_channel::Receiver<DaemonEvent> {
        match self {
            Self::Embedded(e) => e.spawn_event_stream(initial_since),
            Self::Remote(r) => spawn_sse_stream(r.base_url().to_owned(), initial_since),
        }
    }
}
