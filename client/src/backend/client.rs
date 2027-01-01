//! The calls the interface makes to `grcs`. They block, so it makes them from other threads.

use anyhow::Context;

use crate::api::{
    BackendEvent, Contact, Conversation, Health, LinkPreview, Message, SendMessageResult,
};
use crate::backend::OlderMessages;
use crate::backend::events::spawn_event_stream;
use crate::backend::mapper::{
    map_contact, map_health, map_link_preview, map_message, map_thread,
};
use crate::config::Config;

#[derive(Debug, Clone)]
pub struct BackendClient {
    client: grcs::Client,
}

impl BackendClient {
    pub fn from_config(cfg: &Config) -> anyhow::Result<Self> {
        let cfg = grcs::Config::new(cfg.effective_data_dir()?);
        let client = grcs::Client::open(cfg).context("open grcs store")?;
        Ok(Self { client })
    }

    #[cfg(test)]
    pub fn new(client: grcs::Client) -> Self {
        Self { client }
    }

    pub fn latest_seq(&self) -> u64 {
        self.client.status().latest_seq
    }

    pub fn health(&self) -> Health {
        map_health(self.client.status())
    }

    pub fn takeover_session(&self) -> anyhow::Result<Health> {
        self.client.takeover().context("takeover active session")?;
        Ok(map_health(self.client.status()))
    }

    pub fn list_conversations(&self, count: usize) -> anyhow::Result<Vec<Conversation>> {
        let opts = grcs::ThreadListOptions {
            include_archived: false,
            unread_only: false,
            limit: (count > 0).then_some(count),
            before_timestamp_ms: None,
        };
        let threads = self.client.get_threads(opts).context("list threads")?;
        Ok(threads.into_iter().map(map_thread).collect())
    }

    pub fn fetch_messages(&self, conv_id: &str, count: usize) -> anyhow::Result<Vec<Message>> {
        let page = if count == 0 {
            grcs::Page::default()
        } else {
            grcs::Page::new(count)
        };
        let msgs = self
            .client
            .get_messages(conv_id, page)
            .context("fetch messages")?;
        Ok(msgs.into_iter().map(map_message).collect())
    }

    pub fn sync_messages(
        &self,
        conv_id: &str,
        count: usize,
    ) -> anyhow::Result<Option<Vec<Message>>> {
        let msgs = self
            .client
            .sync_messages(conv_id, count)
            .context("sync messages")?;
        Ok(msgs.map(|list| list.into_iter().map(map_message).collect()))
    }

    pub fn fetch_older_messages(
        &self,
        oldest: &Message,
        count: usize,
    ) -> anyhow::Result<OlderMessages> {
        let thread_id = &oldest.conversation_id;
        let page = grcs::Page::before(count, oldest.timestamp_ms, &oldest.id);
        let (msgs, from_phone) = match self.client.sync_older_messages(thread_id, page.clone()) {
            Ok(msgs) => (msgs, true),
            Err(grcs::Error::NotConnected) => {
                let local = self.client.get_messages(thread_id, page)?;
                // Only the phone knows whether the thread really starts here.
                anyhow::ensure!(!local.is_empty(), "no older messages stored, and offline");
                (local, false)
            }
            Err(err) => return Err(err).context("fetch older messages"),
        };
        Ok(OlderMessages {
            messages: msgs.into_iter().map(map_message).collect(),
            from_phone,
        })
    }

    pub fn send_message(
        &self,
        conv_id: &str,
        text: &str,
        reply_to_id: Option<&str>,
    ) -> anyhow::Result<SendMessageResult> {
        let mut opts = grcs::SendOptions::default();
        if let Some(reply_id) = reply_to_id.map(str::trim).filter(|s| !s.is_empty()) {
            opts.reply_to_message_id = Some(reply_id.to_owned());
        }
        let sent = self
            .client
            .send_text(conv_id, text, opts)
            .context("send text message")?;
        Ok(SendMessageResult {
            tmp_id: sent.id,
            status: sent.status.as_str().to_owned(),
        })
    }

    pub fn send_attachment(
        &self,
        conv_id: &str,
        input: grcs::AttachmentInput,
    ) -> anyhow::Result<()> {
        self.client
            .send_attachment(conv_id, input)
            .context("send attachment")?;
        Ok(())
    }

    pub fn delete_message(&self, message_id: &str) -> anyhow::Result<()> {
        self.client
            .delete_message(message_id)
            .context("delete message")
    }

    pub fn mark_read(&self, conv_id: &str, message_id: &str) -> anyhow::Result<()> {
        if message_id.trim().is_empty() {
            self.client.mark_read(conv_id).context("mark thread read")
        } else {
            self.client
                .mark_message_read(conv_id, message_id)
                .context("mark message read")
        }
    }

    pub fn send_reaction(&self, message_id: &str, emoji: &str, remove: bool) -> anyhow::Result<()> {
        let action = if remove {
            grcs::ReactionAction::Remove(emoji.to_owned())
        } else {
            grcs::ReactionAction::Add(emoji.to_owned())
        };
        self.client.react(message_id, action).context("react")
    }

    pub fn fetch_media(&self, relative_url: &str) -> anyhow::Result<(String, Vec<u8>)> {
        let clean = relative_url
            .split('?')
            .next()
            .unwrap_or("")
            .trim()
            .trim_start_matches('/');

        if let Some(media_id) = clean.strip_prefix("v1/media/") {
            let id = media_id.trim();
            if id.is_empty() {
                anyhow::bail!("missing media id in {relative_url:?}");
            }
            let blob = self.client.get_media(id).context("get media blob")?;
            return Ok((blob.mime_type, blob.data));
        }

        if let Some(contact_id) = clean
            .strip_prefix("v1/contacts/")
            .and_then(|rest| rest.strip_suffix("/avatar"))
        {
            let id = contact_id.trim();
            if id.is_empty() {
                anyhow::bail!("missing contact id in {relative_url:?}");
            }
            let blob = self
                .client
                .get_contact_avatar(id)
                .context("get contact avatar")?
                .ok_or_else(|| anyhow::anyhow!("avatar not found for contact {id}"))?;
            return Ok((blob.mime_type, blob.data));
        }

        anyhow::bail!("unsupported media route: {relative_url}")
    }

    pub fn list_contacts(&self, query: &str, refresh: bool) -> anyhow::Result<Vec<Contact>> {
        let raw = if refresh {
            self.client.refresh_contacts().context("refresh contacts")?
        } else {
            self.client.get_contacts().context("get contacts")?
        };
        let mut contacts: Vec<Contact> = raw.into_iter().map(map_contact).collect();
        let q = query.trim().to_lowercase();
        if !q.is_empty() {
            let q_digits: String = q.chars().filter(|c| c.is_ascii_digit()).collect();
            contacts.retain(|c| {
                c.name.to_lowercase().contains(&q)
                    || c.phone.to_lowercase().contains(&q)
                    || c.formatted_phone.to_lowercase().contains(&q)
                    || (!q_digits.is_empty()
                        && c.phone
                            .chars()
                            .filter(|ch| ch.is_ascii_digit())
                            .collect::<String>()
                            .contains(&q_digits))
            });
        }
        Ok(contacts)
    }

    pub fn create_conversation(
        &self,
        phone_numbers: &[String],
        group_name: Option<&str>,
    ) -> anyhow::Result<Conversation> {
        let refs: Vec<&str> = phone_numbers.iter().map(String::as_str).collect();
        let thread = self
            .client
            .get_or_create_group_thread(&refs, group_name)
            .context("get or create conversation")?;
        Ok(map_thread(thread))
    }

    pub fn fetch_link_preview(&self, target_url: &str) -> anyhow::Result<LinkPreview> {
        let preview = self
            .client
            .fetch_link_preview(target_url)
            .context("fetch link preview")?;
        Ok(map_link_preview(preview))
    }

    pub fn spawn_event_stream(&self, initial_since: u64) -> async_channel::Receiver<BackendEvent> {
        spawn_event_stream(self.client.clone(), initial_since)
    }
}
